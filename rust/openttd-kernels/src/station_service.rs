/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Station cargo-service state, acceptance, ratings, rerouting, and vehicle load/unload policy.
//!
//! Covers `GoodsEntry` scalar fields, station loading queues, tick and monthly loops, and
//! cargo movement between stations and vehicles.
//!
//! The state lives in the station's record, [`BaseStation`]: the declared members with `goods:
//! [GoodsEntry; NUM_CARGO]`, `queue: Vec<*mut QueueEntry>` (individually heap-allocated
//! linked-list nodes) and `catchment: crate::station::Catchment`.
//! External dependencies arrive through `World`, `Links` and `Loading`; `LoadingContext`,
//! `RefitContext` and `VehicleCargo` operate directly on `crate::cargo_storage` cargo lists.
//!
//! Entry points include the `extern "C"` exports (`openttd_rust_goods_convert_state`,
//! `openttd_rust_station_acceptance`, and `openttd_rust_station_acceptance_mask`) plus internal
//! `acceptance_mask`, `update_station_acceptance`, `station_monthly_loop`,
//! `move_goods_to_station`, `reroute_cargo`, `on_tick_station`, `prepare_unload`,
//! `load_unload_station`, `load_station`, `modify_rating`, `clear_ratings`, `record_delivery`,
//! `always_accepts`, and `activity`. `LinkGraph` and `LinkGraphJob` storage is Rust-owned
//! (`RustPool`-backed `OpenTTDLiveGraph` in `crate::linkgraph::live` and
//! `OpenTTDLinkGraphJobRecord` behind C++ shells in `src/linkgraph/{linkgraph,linkgraphjob}.h`);
//! native C++ retains the `Station` and `Waypoint` shells, text effects and
//! `LinkGraph`/`LinkGraphJob` C++ shells. The station record owns each `GoodsEntry`'s data.
//!
//! A record's address remains stable for the shell lifetime, including indexed loading and
//! retired-station reuse. Each `QueueEntry` stays raw-owned without `&mut` or `Box` reborrows
//! until erased or freed with its record after native aliases end, because native
//! iterators retain raw `*mut QueueEntry` pointers. All accesses are serialized by the game-state
//! mutex and use immediate field-sized reads/writes so no Rust borrow survives a callback or
//! reentry.
#![allow(
    unsafe_code,
    clippy::missing_safety_doc,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
use crate::base_consist::VehicleFlag;
use crate::base_station_base::{self, BaseStation, Station, goods, is_in_use, xy};
use crate::bitmath_func::{clr_bit64, gb, has_bit, has_bit64, set_bit64};
use crate::cargo_payment::{CARGO_PAYMENT_POOL, CargoPayment};
use crate::cargo_storage::{StationCargoList, VehicleCargoList};
use crate::cargo_type::{CargoArray, CargoType, CargoTypes};
use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket, MoveToAction};
use crate::cargotype::{CargoClass, CargoClasses, is_cargo_in_class};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::linkgraph::live::{self, LinkGraph};
use crate::linkgraph_type::DistributionType;
use crate::math::{ceil_div, clamp_to_u8, clamp_to_u16};
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlag, NewsReference, NewsStyle, NewsType};
use crate::order_type::{OrderLoadType, OrderType, OrderUnloadType};
use crate::services::Services as Shared;
use crate::services_assert::{native_assert, native_check};
use crate::station_base::goods_entry::{
    self, State as GoodsState, States as GoodsStates, convert_state,
};
use crate::station_base::{
    GoodsEntry, INITIAL_STATION_RATING, MAX_STATION_RATING, goods_node,
    has_vehicle_ever_tried_loading,
};
use crate::station_type::AirportAnimationTrigger;
use crate::station_type::StationAnimationTrigger;
use crate::station_type::StationRandomTrigger;
use crate::station_type::{StationFacilities, StationFacility, StationID};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_NEWS_STATION_NO_LONGER_ACCEPTS_CARGO_LIST, STR_NEWS_STATION_NOW_ACCEPTS_CARGO_LIST,
    STR_NULL,
};
use crate::tile_type::TILE_SIZE;
use crate::timer_game_economy::{EconomyDate, EconomyTime};
use crate::timer_game_tick::{
    STATION_ACCEPTANCE_TICKS, STATION_LINKGRAPH_TICKS, STATION_RATING_TICKS,
};
use crate::vehicle::VehicleRef;
use crate::vehicle::visits::{Services as Visits, refresh_links};
use crate::vehicle_base::{VehState, VehStates, VehicleRecord};
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::VehicleType;
use crate::widgets::station_widget::StationViewWidgets;
use crate::window_func::set_window_dirty;
use crate::window_type::{WindowClass, WindowNumber};
/// `GoodsEntry::ConvertState`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_goods_convert_state(status: u8) -> u8 {
    convert_state(GoodsStates::from_base(status))
}

/// `HasBit(st->always_accepted, cargo)`.
///
/// # Safety
/// Live serialized station owner; no callback occurs during these accesses.
pub(crate) unsafe fn always_accepts(st: *const BaseStation, cargo: CargoType) -> bool {
    // SAFETY: This function's contract; a field-sized load.
    let always_accepted = unsafe { (*st).members.always_accepted };
    has_bit64(always_accepted.base(), cargo.base())
}
/// `DeliverGoods`'s `status.Set({EverAccepted, CurrentMonth, AcceptedBigtick})`.
///
/// # Safety
/// Live serialized station owner and valid cargo slot.
pub(crate) unsafe fn record_delivery(st: *mut BaseStation, cargo: CargoType) {
    let ge = goods(st, cargo);
    let mut status = GoodsEntry::status(ge);
    status.set(GoodsState::EverAccepted);
    status.set(GoodsState::CurrentMonth);
    status.set(GoodsState::AcceptedBigtick);
    set_goods_status(ge, status);
}
/// Clear every goods rating at the failed-bribe point, without crossing back
/// into the native station shell.
/// # Safety
/// The caller supplies a live serialized station owner.
pub(crate) unsafe fn clear_ratings(st: *mut BaseStation) {
    // SAFETY: No callback or other access while the immediate slots are written.
    for cargo in unsafe { &mut (*st).members.goods } {
        cargo.rating = 0;
    }
}
/// Activity fields consumed together after a station-radius filter.
#[repr(C)]
pub struct StationActivity {
    /// Canonical number of days since loading.
    pub time_since_load: u8,
    /// Canonical number of days since unloading.
    pub time_since_unload: u8,
}

/// Read the canonical fields without retaining a borrow across native callbacks.
///
/// # Safety
/// `st` is a live station owner whose fields are not being accessed concurrently.
pub(crate) unsafe fn activity(st: *const BaseStation) -> StationActivity {
    // SAFETY: Immediate field-sized reads from the caller's live serialized owner.
    unsafe {
        StationActivity {
            time_since_load: (&raw const (*st).members.time_since_load).read(),
            time_since_unload: (&raw const (*st).members.time_since_unload).read(),
        }
    }
}
pub struct QueueEntry {
    /// The vehicle's record; between loading and pointer fixing, its saved reference number.
    vehicle: *mut VehicleRecord,
    next: *mut QueueEntry,
}
unsafe fn queue_relink(st: *mut BaseStation) {
    let mut next = std::ptr::null_mut();
    // Borrow only the private vector of handles, never a live exported node.
    for &entry in unsafe { &(*st).queue }.iter().rev() {
        unsafe {
            (&raw mut (*entry).next).write(next);
        }
        next = entry;
    }
}
/// `st->loading_vehicles.size()`.
///
/// # Safety
/// `st` is a live owner.
#[cfg(test)]
pub(crate) unsafe fn loading_vehicles_size(st: *const BaseStation) -> usize {
    unsafe { (*st).queue.len() }
}
/// `st->loading_vehicles.push_back(vehicle)`.
///
/// # Safety
/// `st` is a live owner and no queue node is borrowed.
pub(crate) unsafe fn loading_vehicles_push_back(st: *mut BaseStation, vehicle: *mut VehicleRecord) {
    let entry = Box::into_raw(Box::new(QueueEntry {
        vehicle,
        next: std::ptr::null_mut(),
    }));
    unsafe {
        if let Some(&last) = (*st).queue.last() {
            (&raw mut (*last).next).write(entry);
        }
        (*st).queue.push(entry);
    }
}
/// `st->loading_vehicles.remove(vehicle)`.
///
/// # Safety
/// `st` is a live owner; no removed node is used afterwards.
pub(crate) unsafe fn loading_vehicles_remove(st: *mut BaseStation, vehicle: *mut VehicleRecord) {
    unsafe {
        (*st).queue.retain(|&entry| {
            if (&raw const (*entry).vehicle).read() == vehicle {
                drop(Box::from_raw(entry));
                false
            } else {
                true
            }
        });
        queue_relink(st);
    }
}
/// `st->loading_vehicles.clear()`.
///
/// # Safety
/// `st` is a live owner; no node is used afterwards.
pub(crate) unsafe fn loading_vehicles_clear(st: *mut BaseStation) {
    for entry in unsafe { (*st).queue.drain(..) } {
        unsafe {
            drop(Box::from_raw(entry));
        }
    }
}
/// `st->loading_vehicles.begin()`; null at the end.
///
/// # Safety
/// `st` is a live owner.
pub(crate) unsafe fn loading_vehicles_begin(st: *const BaseStation) -> *mut QueueEntry {
    unsafe { (*st).queue.first().copied().unwrap_or(std::ptr::null_mut()) }
}
/// `++it` over `st->loading_vehicles`; null at the end.
///
/// # Safety
/// `entry` is a live node.
pub(crate) unsafe fn loading_vehicles_next(entry: *const QueueEntry) -> *mut QueueEntry {
    unsafe { (&raw const (*entry).next).read() }
}
/// `*it` over `st->loading_vehicles`: the vehicle's record.
///
/// # Safety
/// `entry` is a live node.
pub(crate) unsafe fn loading_vehicles_value(entry: *const QueueEntry) -> *mut VehicleRecord {
    unsafe { (&raw const (*entry).vehicle).read() }
}
/// `st->loading_vehicles.erase(it)`, returning the successor.
///
/// # Safety
/// `entry` is a live node of this owner.
pub(crate) unsafe fn loading_vehicles_erase(
    st: *mut BaseStation,
    entry: *mut QueueEntry,
) -> *mut QueueEntry {
    let successor = unsafe { (&raw const (*entry).next).read() };
    let index = unsafe {
        (*st)
            .queue
            .iter()
            .position(|&node| node == entry)
            .unwrap_unchecked()
    };
    unsafe {
        let entry = (*st).queue.remove(index);
        drop(Box::from_raw(entry));
        queue_relink(st);
    }
    successor
}

#[repr(C)]
pub struct World {
    pub(crate) graphs: &'static live::Services,
    pub(crate) environment: crate::services::EnvironmentServices,
    pub(crate) delete_station: extern "C" fn(*mut BaseStation),
    pub(crate) shared: *const crate::services::Services,
}
impl World {
    /// `_settings_game.linkgraph.GetDistributionType(cargo)`, read at each call.
    #[expect(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn distribution_type(&self, cargo: CargoType) -> DistributionType {
        // SAFETY: The station table names the process-lifetime shared table.
        unsafe { &*self.shared }.settings().distribution_type(cargo)
    }
    fn random(&self) -> u32 {
        // SAFETY: the immutable shared table outlives this synchronous entry.
        let shared = unsafe { &*self.shared };
        (shared.random)(shared.context)
    }
    /// The shared table.
    #[expect(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn shared(&self) -> &Shared {
        // SAFETY: The table names the immutable process-lifetime shared table.
        unsafe { &*self.shared }
    }
    /// `st->owner == _local_company`.
    fn local_owner(&self, st: *mut BaseStation) -> bool {
        // SAFETY: The shared table is immutable for the process lifetime.
        let local = unsafe { ((*self.shared).local_company)() };
        base_station_base::owner(st) == CompanyID::from_base(local)
    }
    /// `_settings_game.order.selectgoods`, from the settings catalog.
    fn selectgoods(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
        unsafe { (*self.shared).settings().selectgoods.read() }
    }
}
// Field-sized operations avoid owner borrows while C++ aliases are live. A copied
// observation is used only up to the next original write/observation point.
/// `ge->status = status`.
#[expect(unsafe_code, reason = "a field-sized store to the live goods entry")]
pub(crate) fn set_goods_status(ge: *mut GoodsEntry, status: GoodsStates) {
    // SAFETY: The module's contract: an entry of a live, serialized station record.
    unsafe { (&raw mut (*ge).status).write(status) };
}
/// `GoodsEntry::HasRating()` of a live station owner.
pub(crate) fn has_rating(st: *mut BaseStation, cargo: CargoType) -> bool {
    GoodsEntry::has_rating(goods(st, cargo))
}
/// `GetAcceptanceMask`: get a mask of the cargo types that the station accepts.
pub(crate) unsafe fn acceptance_mask(st: *mut BaseStation) -> CargoTypes {
    let mut mask = 0;
    for cargo in 0..CargoType::NUM_CARGO.base() {
        if GoodsEntry::status(goods(st, CargoType::from_base(cargo))).test(GoodsState::Acceptance) {
            set_bit64(&mut mask, cargo);
        }
    }
    CargoTypes::from_base(mask)
}
/// Native facade for the canonical `GetAcceptanceMask` reducer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_acceptance_mask(st: *mut BaseStation) -> u64 {
    unsafe { acceptance_mask(st) }.base()
}
/// `TruncateCargo`: truncate the cargo by a specific amount.
unsafe fn truncate_cargo(
    st: *mut BaseStation,
    cargo: CargoType,
    amount: u32,
    w: &World,
    l: &Links,
) {
    /* If truncating also punish the source stations' ratings to
     * decrease the flow of incoming cargo. */
    let list = GoodsEntry::cargo(goods(st, cargo));
    if list.is_null() {
        return;
    }
    let mut waiting_per_source = crate::cargo_storage::StationCargoAmountMap::new();
    // SAFETY: The goods entry's live list and the immutable storage table.
    unsafe {
        crate::cargo_storage::StationCargoList::truncate(
            list,
            l.storage(),
            amount,
            Some(&mut waiting_per_source),
        );
    }
    for (&source, &waiting) in &waiting_per_source {
        let source_station = Station::get_if_valid(w.shared(), source);
        if source_station.is_null() {
            continue;
        }
        let source_ge = goods(source_station, cargo);
        unsafe {
            (&raw mut (*source_ge).max_waiting_cargo)
                .write((*source_ge).max_waiting_cargo.max(waiting));
        }
    }
}
/// Original `ShowRejectOrAcceptNews`: add news item for when a station changes which cargoes
/// it accepts. `cargoes` is the bit mask of cargo types to list; `reject` is true iff the
/// station rejects the cargo types.
fn show_reject_or_accept_news(st: *mut BaseStation, cargoes: CargoTypes, reject: bool) {
    let msg = if reject {
        STR_NEWS_STATION_NO_LONGER_ACCEPTS_CARGO_LIST
    } else {
        STR_NEWS_STATION_NOW_ACCEPTS_CARGO_LIST
    };
    let index = base_station_base::index(st);
    let headline = get_encoded_string(
        msg,
        &[Integer(u64::from(index.base())), Integer(cargoes.base())],
    );
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Station(index).record(),
        ..AddNewsItemArgs::new(
            &headline,
            NewsType::Acceptance,
            NewsStyle::Small,
            NewsFlag::InColour.into(),
        )
    });
}
/// `st->town->statues.Test(st->owner)` of a station whose owner is a valid company.
#[expect(unsafe_code, reason = "a field-sized load of the live town's rights")]
fn town_statue(st: *mut BaseStation, shared: &Shared) -> bool {
    let owner = base_station_base::owner(st);
    if !crate::company_base::is_valid_id(shared, owner) {
        return false;
    }
    let town = base_station_base::town(st);
    // SAFETY: The station's live town; one field-sized load.
    unsafe { (*town).statues }.test(owner)
}
/// Whether the exclusive rights of the station's town are another company's than `company`.
#[expect(unsafe_code, reason = "field-sized loads of the live town's rights")]
fn exclusive_to_other(st: *mut BaseStation, company: CompanyID) -> bool {
    let town = base_station_base::town(st);
    // SAFETY: The station's live town; field-sized loads.
    unsafe { (*town).exclusive_counter > 0 && (*town).exclusivity != company }
}
/// `UpdateStationAcceptance`: update the acceptance for a station.
pub(crate) unsafe fn update_station_acceptance(st: *mut BaseStation, show_msg: bool, w: &World) {
    /* old accepted goods types */
    let old_acc = unsafe { acceptance_mask(st) };
    /* And retrieve the acceptance. */
    let mut acceptance = [0_u32; CargoType::NUM_CARGO.base() as usize];
    // SAFETY: Live owner; the tile procs cannot reset this station's catchment.
    if !unsafe { crate::station::rect_is_empty(st) } {
        let c = crate::station::Ctx::from_shared(unsafe { &*w.shared });
        // SAFETY: Live owner; no reference is created.
        let always: *mut CargoTypes = unsafe { &raw mut (*st).members.always_accepted };
        acceptance = unsafe { crate::station::get_acceptance_around_station(st, always, &c) };
    }
    /* Adjust in case our station only accepts fewer kinds of goods */
    let facilities = base_station_base::facilities(st);
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let mut amt = acceptance[usize::from(cargo.base())];
        /* Make sure the station can accept the goods type. */
        let is_passengers =
            is_cargo_in_class(cargo, CargoClasses::from_element(CargoClass::Passengers));
        if (!is_passengers
            && !facilities.any(
                StationFacilities::from_element(StationFacility::Train)
                    .with(StationFacilities::from_element(StationFacility::TruckStop))
                    .with(StationFacilities::from_element(StationFacility::Airport))
                    .with(StationFacilities::from_element(StationFacility::Dock)),
            ))
            || (is_passengers
                && !facilities.any(
                    StationFacilities::from_element(StationFacility::Train)
                        .with(StationFacilities::from_element(StationFacility::BusStop))
                        .with(StationFacilities::from_element(StationFacility::Airport))
                        .with(StationFacilities::from_element(StationFacility::Dock)),
                ))
        {
            amt = 0;
        }
        let ge = goods(st, cargo);
        let mut status = GoodsEntry::status(ge);
        status.set_to(GoodsState::Acceptance, amt >= 8);
        set_goods_status(ge, status);
        unsafe {
            live::station_demand(st, cargo, amt / 8, w.graphs);
        }
    }
    /* Only show a message in case the acceptance was actually changed. */
    let new_acc = unsafe { acceptance_mask(st) };
    if old_acc == new_acc {
        return;
    }
    /* show a message to report that the acceptance was changed? */
    if show_msg && w.local_owner(st) && is_in_use(st) {
        /* Combine old and new masks to get changes */
        let accepts = CargoTypes::from_base(new_acc.base() & !old_acc.base());
        let rejects = CargoTypes::from_base(!new_acc.base() & old_acc.base());
        /* Show news message if there are any changes */
        if accepts.base() != 0 {
            show_reject_or_accept_news(st, accepts, false);
        }
        if rejects.base() != 0 {
            show_reject_or_accept_news(st, rejects, true);
        }
    }
    /* redraw the station view since acceptance changed */
    crate::station_cmd::set_station_widget_dirty(st, StationViewWidgets::WID_SV_ACCEPT_RATING_LIST);
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_acceptance(
    st: *mut BaseStation,
    world: *const World,
    show: u8,
) {
    unsafe { update_station_acceptance(st, show != 0, &*world) };
}
/// `TriggerWatchedCargoCallbacks`: run the watched cargo callback for all houses in the
/// catchment area.
unsafe fn trigger_watched_cargo_callbacks(st: *mut BaseStation, w: &World) {
    /* Collect cargoes accepted since the last big tick. */
    let mut cargoes = CargoTypes::from_base(0);
    for cargo_type in 0..CargoType::NUM_CARGO.base() {
        let cargo_type = CargoType::from_base(cargo_type);
        if GoodsEntry::status(goods(st, cargo_type)).test(GoodsState::AcceptedBigtick) {
            cargoes.set_bit(cargo_type);
        }
    }
    /* Anything to do? */
    if cargoes.base() == 0 {
        return;
    }
    // The immutable shared table outlives this entry.
    let shared = unsafe { &*w.shared };
    let c = crate::station::Ctx::from_shared(shared);
    /* Loop over all houses in the catchment. */
    let world = crate::map_func::World::new(shared);
    // SAFETY: Live owner; house animation triggers cannot reset its catchment.
    unsafe {
        crate::station::for_each_catchment_tile(st, &c, |tile| {
            if world.kind(tile) == crate::tile_type::TileType::MP_HOUSE {
                crate::town::house::trigger_house_animation_watched_cargo_accepted(
                    c.c.town, shared, tile, cargoes,
                );
            }
        });
    }
}
/// `byte_inc_sat`: increment a byte, saturating at its maximum.
fn byte_inc_sat(p: *mut u8) {
    // SAFETY: Callers pass a live field of a serialized station owner.
    unsafe {
        let b = p.read().wrapping_add(1);
        if b != 0 {
            p.write(b);
        }
    }
}
/// `UpdateStationRating`: periodic update of a station's rating.
#[allow(clippy::too_many_lines)]
unsafe fn update_station_rating(st: *mut BaseStation, w: &World, l: &Links) {
    const WAITING_CARGO_THRESHOLD: u32 = 1 << 12;
    const WAITING_CARGO_CUT_FACTOR: u32 = 1 << 6;
    const MAX_WAITING_CARGO: u32 = 1 << 15;
    let mut waiting_changed = false;
    // SAFETY: The module's contract: the live, serialized station record; no reference is created.
    byte_inc_sat(unsafe { &raw mut (*st).members.time_since_load });
    // SAFETY: The module's contract: the live, serialized station record; no reference is created.
    byte_inc_sat(unsafe { &raw mut (*st).members.time_since_unload });
    for cs in crate::cargotype::iterate() {
        let cargo = cs.index();
        let ge = goods(st, cargo);
        /* The station might not currently be moving this cargo. */
        if !goods_entry::has_rating(GoodsEntry::status(ge)) {
            /* Slowly increase the rating back to its original level in the case we
             *  didn't deliver cargo yet to this station. This happens when a bribe
             *  failed while you didn't moved that cargo yet to a station. */
            let rating = GoodsEntry::rating(ge);
            if rating < INITIAL_STATION_RATING {
                // SAFETY: The module's contract; a field-sized store.
                unsafe { (&raw mut (*ge).rating).write(rating + 1) };
            }
            /* Nothing else to do with this cargo. */
            continue;
        }
        // SAFETY: The module's contract: the live, serialized station record; no reference is created.
        byte_inc_sat(unsafe { &raw mut (*ge).time_since_pickup });
        /* If this cargo hasn't been picked up in a long time, get rid of it. */
        if GoodsEntry::time_since_pickup(ge) == 255 && w.selectgoods() {
            let mut status = GoodsEntry::status(ge);
            status.reset(GoodsState::Rating);
            set_goods_status(ge, status);
            // SAFETY: The module's contract; a field-sized store, then the live station and tables.
            unsafe {
                (&raw mut (*ge).last_speed).write(0);
                truncate_cargo(st, cargo, u32::MAX, w, l);
            }
            waiting_changed = true;
            continue;
        }
        let mut skip = false;
        let mut rating = 0_i32;
        // SAFETY: Null or the station's live list, read before any call.
        let list = unsafe { GoodsEntry::cargo(ge).as_ref() };
        let mut waiting = list.map_or(0, StationCargoList::available_count);
        /* num_dests is at least 1 if there is any cargo as
         * StationID::Invalid() is also a destination.
         */
        // The original's `static_cast<uint>` of the map size.
        let num_dests = list.map_or(0, |list| list.map_size() as u32);
        /* Average amount of cargo per next hop, but prefer solitary stations
         * with only one or two next hops. They are allowed to have more
         * cargo waiting per next hop.
         * With manual cargo distribution waiting_avg = waiting / 2 as then
         * StationID::Invalid() is the only destination.
         */
        let waiting_avg = waiting / num_dests.wrapping_add(1);
        if crate::cheat::station_rating() {
            unsafe {
                (&raw mut (*ge).rating).write(MAX_STATION_RATING);
            }
            rating = i32::from(MAX_STATION_RATING);
            skip = true;
        } else if cs
            .callback_mask()
            .test(crate::newgrf_callbacks::CargoCallbackMask::StationRatingCalc)
        {
            /* Perform custom station rating. If it succeeds the speed, days in transit and
             * waiting cargo ratings must not be executed. */
            /* NewGRFs expect last speed to be 0xFF when no vehicle has arrived yet. */
            let last_speed = if has_vehicle_ever_tried_loading(unsafe { (*ge).last_speed }) {
                u32::from(unsafe { (*ge).last_speed })
            } else {
                0xFF
            };
            let var18 = unsafe {
                u32::from(clamp_to_u8(i64::from((*ge).time_since_pickup)))
                    | (u32::from(clamp_to_u16(i64::from((*ge).max_waiting_cargo))) << 8)
                    | (u32::from(clamp_to_u8(i64::from(last_speed))) << 24)
            };
            /* Convert to the 'old' vehicle types */
            // SAFETY: The module's contract: the live, serialized station record; a field-sized load.
            let last_vehicle_type =
                VehicleType::from_underlying(unsafe { (*st).members.last_vehicle_type });
            let var10 = if last_vehicle_type == VehicleType::VEH_INVALID {
                0x0
            } else {
                u32::from(last_vehicle_type.to_underlying()) + 0x10
            };
            let callback = crate::cargo_registry::get_cargo_callback(
                crate::newgrf_callbacks::CallbackID::CBID_CARGO_STATION_RATING_CALC,
                var10,
                var18,
                cs,
                crate::newgrf_spritegroup::RegisterSpan::EMPTY,
            );
            if callback != crate::newgrf_callbacks::CALLBACK_FAILED {
                skip = true;
                rating = gb(u32::from(callback), 0, 14) as i32;
                /* Simulate a 15 bit signed value */
                if has_bit(callback, 14) {
                    rating -= 0x4000;
                }
            }
        }
        if !skip {
            let b = i32::from(unsafe { (*ge).last_speed }) - 85;
            if b >= 0 {
                rating += b >> 2;
            }
            let mut waittime = GoodsEntry::time_since_pickup(ge);
            // SAFETY: The module's contract: the live, serialized station record; a field-sized load.
            if VehicleType::from_underlying(unsafe { (*st).members.last_vehicle_type })
                == VehicleType::VEH_SHIP
            {
                waittime >>= 2;
            }
            if waittime <= 21 {
                rating += 25;
            }
            if waittime <= 12 {
                rating += 25;
            }
            if waittime <= 6 {
                rating += 45;
            }
            if waittime <= 3 {
                rating += 35;
            }
            rating -= 90;
            let max_waiting_cargo = unsafe { (*ge).max_waiting_cargo };
            if max_waiting_cargo <= 1500 {
                rating += 55;
            }
            if max_waiting_cargo <= 1000 {
                rating += 35;
            }
            if max_waiting_cargo <= 600 {
                rating += 10;
            }
            if max_waiting_cargo <= 300 {
                rating += 20;
            }
            if max_waiting_cargo <= 100 {
                rating += 10;
            }
        }
        if town_statue(st, w.shared()) {
            rating += 26;
        }
        let age = unsafe { (*ge).last_age };
        if age < 3 {
            rating += 10;
        }
        if age < 2 {
            rating += 10;
        }
        if age < 1 {
            rating += 13;
        }
        {
            // old rating
            let or_ = i32::from(unsafe { (*ge).rating });
            /* only modify rating in steps of -2, -1, 0, 1 or 2 */
            let new_rating = clamp_to_u8(i64::from(or_ + crate::math::clamp(rating - or_, -2, 2)));
            unsafe {
                (&raw mut (*ge).rating).write(new_rating);
            }
            rating = i32::from(new_rating);
            /* if rating is <= 64 and more than 100 items waiting on average per destination,
             * remove some random amount of goods from the station */
            if rating <= 64 && waiting_avg >= 100 {
                let mut dec = w.random() & 0x1F;
                if waiting_avg < 200 {
                    dec &= 7;
                }
                waiting = waiting.wrapping_sub((dec + 1).wrapping_mul(num_dests));
                waiting_changed = true;
            }
            /* if rating is <= 127 and there are any items waiting, maybe remove some goods. */
            if rating <= 127 && waiting != 0 {
                let r = w.random();
                if rating <= gb(r, 0, 7) as i32 {
                    /* Need to have int, otherwise it will just overflow etc. */
                    waiting = (waiting as i32)
                        .wrapping_sub((gb(r, 8, 2) + 1).wrapping_mul(num_dests) as i32)
                        .max(0) as u32;
                    waiting_changed = true;
                }
            }
            /* At some point we really must cap the cargo. Previously this
             * was a strict 4095, but now we'll have a less strict, but
             * increasingly aggressive truncation of the amount of cargo. */
            if waiting > WAITING_CARGO_THRESHOLD {
                let difference = waiting - WAITING_CARGO_THRESHOLD;
                waiting -= difference / WAITING_CARGO_CUT_FACTOR;
                waiting = waiting.min(MAX_WAITING_CARGO);
                waiting_changed = true;
            }
            /* We can't truncate cargo that's already reserved for loading.
             * Thus StoredCount() here. */
            let list = if waiting_changed {
                // SAFETY: Null or the station's live list, looked up once the guard needs it.
                unsafe { GoodsEntry::cargo(ge).as_ref() }
            } else {
                None
            };
            let available = || list.map_or(0, StationCargoList::available_count);
            if waiting_changed && waiting < available() {
                /* Feed back the exact own waiting cargo at this station for the
                 * next rating calculation. */
                unsafe {
                    (&raw mut (*ge).max_waiting_cargo).write(0);
                    truncate_cargo(st, cargo, available() - waiting, w, l);
                }
            } else {
                /* If the average number per next hop is low, be more forgiving. */
                unsafe {
                    (&raw mut (*ge).max_waiting_cargo).write(waiting_avg);
                }
            }
        }
    }
    if waiting_changed {
        set_window_dirty(
            WindowClass::WC_STATION_VIEW,
            WindowNumber::from(base_station_base::index(st)),
        ); // update whole window
    } else {
        crate::station_cmd::set_station_widget_dirty(
            st,
            StationViewWidgets::WID_SV_ACCEPT_RATING_LIST,
        ); // update only ratings list
    }
}
/// The economy monthly loop for stations (`_economy_stations_monthly`).
pub(crate) unsafe fn station_monthly_loop(w: &World) {
    for st in Station::iterate(w.shared()) {
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let ge = goods(st, cargo);
            let mut status = GoodsEntry::status(ge);
            status.set_to(GoodsState::LastMonth, status.test(GoodsState::CurrentMonth));
            status.reset(GoodsState::CurrentMonth);
            set_goods_status(ge, status);
        }
    }
}

/// `UpdateStationWaiting`.
unsafe fn update_station_waiting(
    st: *mut BaseStation,
    cargo: CargoType,
    mut amount: u32,
    source: crate::source_type::Source,
    w: &World,
    visits: &Visits,
) -> u32 {
    /* We can't allocate a CargoPacket? Then don't do anything
     * at all; i.e. just discard the incoming cargo. */
    if !CARGOPACKET_POOL.can_allocate(1) {
        return 0;
    }
    let ge = goods(st, cargo);
    amount = amount.wrapping_add(u32::from(unsafe { (*ge).amount_fract }));
    unsafe {
        (&raw mut (*ge).amount_fract).write(gb(amount, 0, 8) as u8);
    }
    amount >>= 8;
    /* No new "real" cargo item yet. */
    if amount == 0 {
        return 0;
    }
    let links = visits.links;
    let storage = links.storage();
    let index = base_station_base::index(st);
    let flows = GoodsEntry::flows(ge);
    // SAFETY: The goods entry's flows, null or live, which the draw does not change.
    let next = unsafe {
        crate::station_base::goods_get_via_source(flows, index, |limit| {
            storage.shared().random_range(limit)
        })
    };
    let list = GoodsEntry::get_or_create_cargo(ge);
    let packet = CargoPacket::create(storage.shared(), index, amount as u16, source);
    // SAFETY: The goods entry's live list and the new packet, which no list holds.
    unsafe { StationCargoList::append(list, packet, next) };
    unsafe {
        live::station_supply(st, cargo, amount, w.graphs, visits.schedule);
    }
    if !goods_entry::has_rating(GoodsEntry::status(ge)) {
        crate::station_cmd::station_list_invalidation(st, 0);
        let mut status = GoodsEntry::status(ge);
        status.set(GoodsState::Rating);
        set_goods_status(ge, status);
    }
    let xy = base_station_base::xy(st);
    crate::newgrf_station::trigger_station_randomisation(
        st,
        xy,
        StationRandomTrigger::NewCargo,
        cargo,
    );
    crate::newgrf_station::trigger_station_animation(
        st,
        xy,
        StationAnimationTrigger::NewCargo,
        cargo,
    );
    crate::newgrf_airport::trigger_airport_animation(
        Station::from(st),
        AirportAnimationTrigger::NewCargo,
        cargo,
    );
    crate::newgrf_roadstop::trigger_road_stop_randomisation(
        st,
        xy,
        StationRandomTrigger::NewCargo,
        cargo,
    );
    crate::newgrf_roadstop::trigger_road_stop_animation(
        st,
        xy,
        StationAnimationTrigger::NewCargo,
        cargo,
    );
    set_window_dirty(
        WindowClass::WC_STATION_VIEW,
        WindowNumber::from(base_station_base::index(st)),
    );
    crate::station_base::mark_tiles_dirty(w.shared(), st, true);
    amount
}
/// `CanMoveGoodsToStation`, after the caller's observation of the station's owner.
fn can_move_goods_to_station(
    st: *mut BaseStation,
    owner: Owner,
    cargo: CargoType,
    w: &World,
) -> bool {
    /* Is the station reserved exclusively for somebody else? */
    if owner != Owner::OWNER_NONE && exclusive_to_other(st, owner) {
        return false;
    }
    let ge = goods(st, cargo);
    /* Lowest possible rating, better not to give cargo anymore. */
    if unsafe { (*ge).rating } == 0 {
        return false;
    }
    /* Selectively servicing stations, and not this one. */
    if w.selectgoods() && !has_vehicle_ever_tried_loading(unsafe { (*ge).last_speed }) {
        return false;
    }
    let facilities = base_station_base::facilities(st);
    if is_cargo_in_class(cargo, CargoClasses::from_element(CargoClass::Passengers)) {
        /* Passengers are never served by just a truck stop. */
        if facilities == StationFacilities::from_element(StationFacility::TruckStop) {
            return false;
        }
    } else {
        /* Non-passengers are never served by just a bus stop. */
        if facilities == StationFacilities::from_element(StationFacility::BusStop) {
            return false;
        }
    }
    true
}
/// `MoveGoodsToStation` over a live station set.
/// # Safety
/// `stations`, `world` and `visits` are live for the call; the set may be
/// re-read between station observations.
pub(crate) unsafe fn move_goods_to_station(
    cargo: CargoType,
    mut amount: u32,
    source: crate::source_type::Source,
    all_stations: *const crate::station::StationList,
    exclusivity: Owner,
    world: *const World,
    visits: &Visits,
) -> u32 {
    /* Return if nothing to do. Also the rounding below fails for 0. */
    if amount == 0 {
        return 0;
    }
    let w = unsafe { &*world };
    // `st->goods[cargo].rating`, through the owner resolved once per station.
    let rating = |st| u32::from(GoodsEntry::rating(goods(st, cargo)));
    let mut first_station = None;
    // The station, its company and its share of the cargo.
    let mut used_stations: Vec<(*mut BaseStation, Owner, u32)> = Vec::new();
    // SAFETY: Caller contract; observations below do not change station sets.
    unsafe {
        crate::station::for_each_station(all_stations, |entry| {
            let st = entry.station;
            let owner = base_station_base::owner(st);
            if exclusivity != Owner::INVALID_OWNER && exclusivity != owner {
                return;
            }
            if !can_move_goods_to_station(st, owner, cargo, w) {
                return;
            }
            /* Avoid allocating a vector if there is only one station to significantly
             * improve performance in this common case. */
            let Some(first) = first_station else {
                first_station = Some((st, owner, 0));
                return;
            };
            if used_stations.is_empty() {
                used_stations.reserve(2);
                used_stations.push(first);
            }
            used_stations.push((st, owner, 0));
        });
    };
    /* no stations around at all? */
    let Some((first_station, _, _)) = first_station else {
        return 0;
    };
    if used_stations.is_empty() {
        /* only one station around */
        amount = amount.wrapping_mul(rating(first_station) + 1);
        return unsafe { update_station_waiting(first_station, cargo, amount, source, w, visits) };
    }
    let mut company_best = [0_u32; Owner::OWNER_END.base() as usize]; // best rating for each company, including OWNER_NONE
    let mut company_sum = [0_u32; Owner::OWNER_END.base() as usize]; // sum of ratings for each company
    let mut best_rating = 0;
    let mut best_sum = 0_u32; // sum of best ratings for each company
    for &(st, owner, _) in &used_stations {
        let owner = usize::from(owner.base());
        let rating = rating(st);
        if rating > company_best[owner] {
            best_sum = best_sum.wrapping_add(rating - company_best[owner]); // it's usually faster than iterating companies later
            company_best[owner] = rating;
            if rating > best_rating {
                best_rating = rating;
            }
        }
        company_sum[owner] = company_sum[owner].wrapping_add(rating);
    }
    /* From now we'll calculate with fractional cargo amounts.
     * First determine how much cargo we really have. */
    amount = amount.wrapping_mul(best_rating + 1);
    let mut moving = 0_u32;
    for (st, owner, share) in &mut used_stations {
        let owner = usize::from(owner.base());
        /* Multiply the amount by (company best / sum of best for each company) to get cargo allocated to a company
         * and by (station rating / sum of ratings in a company) to get the result for a single station. */
        *share = amount
            .wrapping_mul(company_best[owner])
            .wrapping_mul(rating(*st))
            / best_sum
            / company_sum[owner];
        moving = moving.wrapping_add(*share);
    }
    /* If there is some cargo left due to rounding issues distribute it among the best rated stations. */
    if amount > moving {
        used_stations.sort_by_key(|&(st, _, _)| std::cmp::Reverse(rating(st)));

        let map = crate::map_func::World::new(unsafe { &*w.shared });
        if map.types.assertions() {
            native_check!((amount - moving) as usize <= used_stations.len());
        }
        for i in 0..amount - moving {
            used_stations[i as usize].2 = used_stations[i as usize].2.wrapping_add(1);
        }
    }
    let mut moved = 0_u32;
    for (st, _, share) in used_stations {
        moved = moved
            .wrapping_add(unsafe { update_station_waiting(st, cargo, share, source, w, visits) });
    }
    moved
}

#[repr(C)]
pub struct Links {
    pub(crate) graphs: &'static live::Services,
    pub(crate) station_resolver: *const crate::newgrf_station::Services,
    pub(crate) vehicle_resolver: *const crate::newgrf_vehicle::Services,
}
impl Links {
    pub(crate) fn storage(&self) -> &crate::cargo_storage::Services {
        unsafe { &*(*self.station_resolver).cargo }
    }
}
/// `RerouteCargo`: reroute cargo of type `cargo` at station `st` or in any vehicles unloading
/// there. Make sure the cargo's new next hop is neither `avoid` nor `avoid2`.
pub(crate) unsafe fn reroute_cargo(
    st: *mut BaseStation,
    cargo: CargoType,
    avoid: StationID,
    avoid2: StationID,
    l: &Links,
) {
    let storage = l.storage();
    let ge = goods(st, cargo);
    /* Reroute cargo in station. */
    let list = GoodsEntry::cargo(ge);
    if !list.is_null() {
        unsafe {
            crate::cargo_storage::StationCargoList::reroute(
                list,
                storage,
                u32::MAX,
                list,
                avoid,
                avoid2,
                ge,
            );
        }
    }
    /* Reroute cargo staged to be transferred. */
    let mut node = unsafe { loading_vehicles_begin(st) };
    while !node.is_null() {
        let mut u = VehicleRef::of_nullable(unsafe { loading_vehicles_value(node) });
        while let Some(vehicle) = u {
            if vehicle.cargo_type() == cargo {
                unsafe {
                    let cargo = vehicle.cargo();
                    crate::cargo_storage::VehicleCargoList::reroute(
                        cargo,
                        storage,
                        u32::MAX,
                        cargo,
                        avoid,
                        avoid2,
                        ge,
                    );
                }
            }
            u = vehicle.next();
        }
        node = unsafe { loading_vehicles_next(node) };
    }
}
/// `DeleteStaleLinks`: check all next hops of cargo packets in this station for existence of
/// a valid link they may use to travel on. Reroute any cargo not having a valid link and
/// remove timed out links found like this from the linkgraph. We're not all links here as
/// that is expensive and useless. A link no one is using doesn't hurt either.
#[allow(clippy::too_many_lines)]
unsafe fn delete_stale_links(from: *mut BaseStation, w: &World, l: &Links, visits: &Visits) {
    let map = crate::map_func::World::new(unsafe { &*w.shared });
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let auto_distributed = w.distribution_type(cargo) != DistributionType::DT_MANUAL;
        let lg = live::station_graph(from, cargo, l.graphs);
        if lg.is_null() {
            continue;
        }
        let node = goods_node(from, cargo);
        let mut to_remove = Vec::new();
        // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
        let count = unsafe { &*lg }.nodes[usize::from(node.base())].edges.len();
        for index in 0..count {
            let (destination, dest_node, last_update) = {
                let g = unsafe { &*lg };
                let e = &g.nodes[usize::from(node.base())].edges[index];
                (
                    g.nodes[usize::from(e.dest_node.base())].station,
                    e.dest_node,
                    e.last_update(),
                )
            };
            let to = Station::get(map.shared, destination);
            let date = crate::timer_game_common::economy_date();
            if map.types.assertions() {
                native_check!(goods_node(to, cargo) == dest_node);
                native_check!(date >= last_update);
            }
            let timeout = EconomyDate::from_base(
                LinkGraph::MIN_TIMEOUT_DISTANCE
                    .wrapping_add(map.dimensions.distance_manhattan(xy(from), xy(to)) >> 3)
                    .cast_signed(),
            );
            if date - last_update > timeout {
                let mut updated = false;
                if auto_distributed {
                    /* Have all vehicles refresh their next hops before deciding to
                     * remove the node. */
                    let mut vehicles = Vec::new();
                    let from_id = base_station_base::index(from);
                    let to_id = base_station_base::index(to);
                    // SAFETY: The links' vehicle resolver is installed for every entry that
                    // holds the links.
                    let orders = unsafe { &*l.vehicle_resolver }.vehicle.orders();
                    for list in crate::orders::iterate_lists(orders) {
                        let mut found_from = false;
                        let mut found_to = false;
                        for index in 0..list.len() {
                            let order = list.order(index).view();
                            if !order.is_type(OrderType::OT_GOTO_STATION)
                                && !order.is_type(OrderType::OT_IMPLICIT)
                            {
                                continue;
                            }
                            let destination = order.get_destination();
                            if destination == from_id {
                                found_from = true;
                                if found_to {
                                    break;
                                }
                            } else if destination == to_id {
                                found_to = true;
                                if found_from {
                                    break;
                                }
                            }
                        }
                        if !found_to || !found_from {
                            continue;
                        }
                        // SAFETY: A live order list has a first shared vehicle, which the
                        // original pushes unchecked.
                        vehicles
                            .push(unsafe { list.get_first_shared_vehicle().unwrap_unchecked() });
                    }
                    // The ground vehicle table, through the vehicle resolver's scheduler.
                    let physics = unsafe { &*l.vehicle_resolver }
                        .vehicle
                        .orders()
                        .scheduler()
                        .train()
                        .physics;
                    let mut iter = 0;
                    while iter < vehicles.len() {
                        let v = vehicles[iter];
                        /* Do not refresh links of vehicles that have been stopped in depot for a long time. */
                        if !crate::vehicle_base::is_stopped_in_depot(v, physics)
                            || date - v.date_of_last_service()
                                <= LinkGraph::STALE_LINK_DEPOT_TIMEOUT
                        {
                            refresh_links(v, false, false, visits); // Don't allow merging. Otherwise lg might get deleted.
                        }
                        // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
                        if unsafe { &*lg }.nodes[usize::from(node.base())].edges[index]
                            .last_update()
                            == date
                        {
                            crate::witness::hit(crate::witness::STATION_STALE_REFRESH);
                            updated = true;
                            break;
                        }
                        let next_shared = crate::orders::next_shared(v);
                        if let Some(next_shared) = next_shared {
                            vehicles[iter] = next_shared;
                            iter += 1;
                        } else {
                            vehicles.remove(iter);
                        }
                        if iter == vehicles.len() {
                            iter = 0;
                        }
                    }
                }
                if !updated {
                    /* If it's still considered dead remove it. */
                    crate::witness::hit(crate::witness::STATION_STALE_REMOVE);
                    to_remove.push(goods_node(to, cargo));
                    let to_index = base_station_base::index(to);
                    let flows = GoodsEntry::flows(goods(from, cargo));
                    unsafe {
                        if !flows.is_null() {
                            (*flows).delete_flows(to_index);
                        }
                        reroute_cargo(from, cargo, to_index, base_station_base::index(from), l);
                    }
                }
            } else {
                // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
                let unrestricted = unsafe { &*lg }.nodes[usize::from(node.base())].edges[index]
                    .last_unrestricted_update;
                if unrestricted != EconomyTime::INVALID_DATE && date - unrestricted > timeout {
                    crate::witness::hit(crate::witness::STATION_STALE_RESTRICT);
                    // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
                    unsafe { &mut *lg }.nodes[usize::from(node.base())].edges[index].restrict();
                    let to_index = base_station_base::index(to);
                    let flows = GoodsEntry::flows(goods(from, cargo));
                    unsafe {
                        if !flows.is_null() {
                            (*flows).restrict_flows(to_index);
                        }
                        reroute_cargo(from, cargo, to_index, base_station_base::index(from), l);
                    }
                } else {
                    // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
                    let restricted = unsafe { &*lg }.nodes[usize::from(node.base())].edges[index]
                        .last_restricted_update;
                    if restricted != EconomyTime::INVALID_DATE && date - restricted > timeout {
                        crate::witness::hit(crate::witness::STATION_STALE_RELEASE);
                        // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
                        unsafe { &mut *lg }.nodes[usize::from(node.base())].edges[index].release();
                    }
                }
            }
        }
        /* Remove dead edges. */
        for r in to_remove {
            // SAFETY: The live graph `station_graph` returned; the borrow ends in this statement.
            unsafe { &mut *lg }.nodes[usize::from(node.base())].remove_edge(r);
        }
        let date = crate::timer_game_common::economy_date();
        if map.types.assertions() {
            native_check!(date >= unsafe { &*lg }.last_compression());
        }
        if date - unsafe { &*lg }.last_compression() > LinkGraph::COMPRESSION_INTERVAL {
            unsafe { &mut *lg }.compress();
        }
    }
}
/// `StationHandleSmallTick`: called for every station each tick.
unsafe fn station_handle_small_tick(st: *mut BaseStation, w: &World, l: &Links) {
    if base_station_base::facilities(st).test(StationFacility::Waypoint) || !is_in_use(st) {
        return;
    }
    let mut b = base_station_base::delete_ctr(st).wrapping_add(1);
    if i32::from(b) >= STATION_RATING_TICKS {
        b = 0;
    }
    base_station_base::set_delete_ctr(st, b);
    if b == 0 {
        unsafe { update_station_rating(st, w, l) };
    }
}
/// `StationHandleBigTick`: called for each station once every 250 ticks. Not all stations
/// will get the tick at the same time. Returns true if the station is still valid (wasn't
/// deleted).
unsafe fn station_handle_big_tick(st: *mut BaseStation, w: &World) -> bool {
    if !is_in_use(st) {
        let delete_ctr = base_station_base::delete_ctr(st).wrapping_add(1);
        base_station_base::set_delete_ctr(st, delete_ctr);
        if delete_ctr >= 8 {
            (w.delete_station)(st);
        }
        return false;
    }
    if Station::is_expected(st) {
        unsafe { trigger_watched_cargo_callbacks(st, w) };
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let ge = goods(st, cargo);
            let mut status = GoodsEntry::status(ge);
            status.reset(GoodsState::AcceptedBigtick);
            set_goods_status(ge, status);
        }
    }
    if !base_station_base::facilities(st).test(StationFacility::Waypoint) {
        unsafe { update_station_acceptance(st, true, w) };
    }
    true
}
/// `OnTick_Station`.
pub(crate) unsafe fn on_tick_station(w: &World, l: &Links, visits: &Visits) {
    if (w.environment.editor)() {
        return;
    }
    for st in BaseStation::iterate(w.shared()) {
        unsafe { station_handle_small_tick(st, w, l) };
        let index = base_station_base::index(st);
        let counter = (w.shared().tick_counter)().wrapping_add(u64::from(index.base()));
        /* Clean up the link graph about once a week. */
        if Station::is_expected(st) && counter % STATION_LINKGRAPH_TICKS as u64 == 0 {
            unsafe { delete_stale_links(st, w, l, visits) };
        }
        /* Spread out big-tick over STATION_ACCEPTANCE_TICKS ticks. */
        /* Stop processing this station if it was deleted */
        if counter % STATION_ACCEPTANCE_TICKS as u64 == 0
            && !unsafe { station_handle_big_tick(st, w) }
        {
            continue;
        }
        /* Spread out station animation over STATION_ACCEPTANCE_TICKS ticks. */
        if counter % STATION_ACCEPTANCE_TICKS as u64 == 0 {
            let xy = base_station_base::xy(st);
            crate::newgrf_station::trigger_station_animation(
                st,
                xy,
                StationAnimationTrigger::AcceptanceTick,
                CargoType::INVALID_CARGO,
            );
            crate::newgrf_roadstop::trigger_road_stop_animation(
                st,
                xy,
                StationAnimationTrigger::AcceptanceTick,
                CargoType::INVALID_CARGO,
            );
            if Station::is_expected(st) {
                crate::newgrf_airport::trigger_airport_animation(
                    Station::from(st),
                    AirportAnimationTrigger::AcceptanceTick,
                    CargoType::INVALID_CARGO,
                );
            }
        }
    }
}

#[repr(C)]
pub struct Loading {
    /// The canonical cargo-list services for in-place vehicle list operations.
    pub(crate) cargo: *const crate::cargo_storage::Services,
    /// `ShowFillingPercent(x, y, z, percent, colour)`.
    pub(crate) show_filling_percent:
        extern "C" fn(i32, i32, i32, u8, u32) -> crate::texteff::TextEffectID,
    pub(crate) station_length_penalty: extern "C" fn() -> bool,
    /// `UpdateFillingPercent(te_id, percent, colour)`.
    pub(crate) update_filling_percent: extern "C" fn(crate::texteff::TextEffectID, u8, u32),
    pub(crate) vehicle: *const crate::vehicle::VehicleServices,
}

/// `v->cargo`: the vehicle's Rust-owned cargo list, resolved once per vehicle entry. Its
/// counts and reassignments run here on the record's list, which is stable for the vehicle's
/// lifetime.
#[derive(Clone, Copy)]
struct VehicleCargo(*mut VehicleCargoList);
impl Loading {
    /// The cargo-list services for in-place list operations.
    pub(crate) fn storage(&self) -> &crate::cargo_storage::Services {
        // SAFETY: The table names the immutable process-lifetime storage table.
        unsafe { &*self.cargo }
    }
}
impl VehicleCargo {
    /// `v->cargo`.
    fn of(v: VehicleRef) -> Self {
        Self(v.cargo())
    }
    /// `StoredCount()`.
    fn stored_count(self) -> u32 {
        // SAFETY: The live vehicle's list; the count read ends before any callback.
        unsafe { (*self.0).stored_count() }
    }
    /// `UnloadCount()`.
    fn unload_count(self) -> u32 {
        // SAFETY: As `stored_count`.
        unsafe { (*self.0).unload_count() }
    }
    /// `TotalCount()`.
    fn total_count(self) -> u32 {
        // SAFETY: As `stored_count`.
        unsafe { (*self.0).total_count() }
    }
    /// `RemainingCount()`.
    fn remaining_count(self) -> u32 {
        // SAFETY: As `stored_count`.
        unsafe { (*self.0).remaining_count() }
    }
    /// `ReservedCount()`.
    fn reserved_count(self) -> u32 {
        // SAFETY: As `stored_count`.
        unsafe { (*self.0).reserved_count() }
    }
    /// `ActionCount(action)`.
    fn action_count(self, action: MoveToAction) -> u32 {
        // SAFETY: As `stored_count`.
        unsafe { (*self.0).action_count(action) }
    }
    /// `Reassign<from, to>(amount)`.
    fn reassign(self, l: &Loading, from: MoveToAction, to: MoveToAction, amount: u32) {
        // SAFETY: The live vehicle's list and the immutable cargo services; no Rust
        // borrow of the list spans the reassignment.
        unsafe {
            crate::cargo_storage::VehicleCargoList::reassign(self.0, l.storage(), from, to, amount)
        };
    }
}
/// `front->GetNextStoppingStation(next_station)`: the next station(s) the vehicle may stop at.
fn get_next_stopping_station(front: VehicleRef) -> Vec<StationID> {
    let mut next_station = Vec::new();
    crate::orders::get_next_stopping_station(front, &mut |station| next_station.push(station));
    next_station
}
/// `v->orders != nullptr`: the vehicle's order list is assigned.
fn has_orders(v: VehicleRef) -> bool {
    let orders = crate::raw_field::read_field!(v.0.as_ptr(), orders);
    !crate::raw_field::read_field!(orders, orders).is_null()
}

/// `IterateVehicleParts`: iterate the articulated parts of a vehicle, also considering the
/// special cases of "normal" aircraft and double headed trains. Apply an action to each
/// vehicle and immediately return false if that action does so. Otherwise return true.
fn iterate_vehicle_parts(v: VehicleRef, mut action: impl FnMut(VehicleRef) -> bool) -> bool {
    let mut w = Some(v);
    while let Some(part) = w {
        if !action(part) {
            return false;
        }
        if part.r#type() == VehicleType::VEH_TRAIN
            && crate::ground_vehicle::is_multiheaded(part.subtype())
            && !action(
                part.other_multiheaded_part()
                    .expect("multiheaded train part has a paired head"),
            )
        {
            return false;
        }
        w = if part.has_articulated_part() {
            part.get_next_articulated_part()
        } else {
            None
        };
    }
    if v.r#type() == VehicleType::VEH_AIRCRAFT && crate::aircraft::is_normal_aircraft(v.subtype()) {
        // SAFETY: A normal aircraft always has its shadow as the next part; the original
        // dereferences `Next()` unchecked.
        return action(unsafe { v.next_unchecked() });
    }
    true
}
/// `MayLoadUnderExclusiveRights`: test whether a vehicle can load cargo at a station even if
/// exclusive transport rights are present.
fn may_load_under_exclusive_rights(st: *mut BaseStation, v: VehicleRef) -> bool {
    if base_station_base::owner(st) != Owner::OWNER_NONE {
        return true;
    }
    !exclusive_to_other(st, v.owner())
}
/// `ReserveConsist`: reserves cargo if the full load order and `improved_load` is set or if
/// the current order allows autorefit.
fn reserve_consist(
    st: *mut BaseStation,
    u: VehicleRef,
    mut consist_capleft: Option<&mut CargoArray>,
    next_station: &[StationID],
    c: &LoadingContext<'_>,
) {
    let w = c.w;
    /* If there is a cargo payment not all vehicles of the consist have tried to do the refit.
     * In that case, only reserve if it's a fixed refit and the equivalent of "articulated chain"
     * a vehicle belongs to already has the right cargo. */
    let order = u.current_order();
    let must_reserve = !order.is_refit() || u.cargo_payment().is_null();
    let map = crate::map_func::World::new(unsafe { &*w.shared });
    let mut current = Some(u);
    while let Some(v) = current {
        if map.types.assertions() {
            native_check!(u32::from(v.cargo_cap()) >= VehicleCargo::of(v).remaining_count());
        }

        /* Exclude various ways in which the vehicle might not be the head of an equivalent of
         * "articulated chain". Also don't do the reservation if the vehicle is going to refit
         * to a different cargo and hasn't tried to do so, yet. */
        let reserve = if v.is_articulated_part() {
            false
        } else {
            let kind = v.r#type();
            (kind != VehicleType::VEH_TRAIN
                || !crate::ground_vehicle::is_rear_dualheaded(v.subtype()))
                && (kind != VehicleType::VEH_AIRCRAFT
                    || crate::aircraft::is_normal_aircraft(v.subtype()))
                && (must_reserve || order.refit_cargo() == v.cargo_type())
        };
        if reserve {
            // `ReserveCargoAction`.
            iterate_vehicle_parts(v, |part| {
                let cap = u32::from(part.cargo_cap());
                let cargo = VehicleCargo::of(part);
                let remaining = cargo.remaining_count();
                if cap > remaining && may_load_under_exclusive_rights(st, part) {
                    c.reserve(st, part, cargo, cap - remaining, next_station);
                }
                true
            });
        }
        if let Some(ref mut consist_capleft) = consist_capleft
            && v.cargo_cap() != 0
        {
            let remaining = VehicleCargo::of(v).remaining_count();
            let cargo = usize::from(v.cargo_type().base());
            consist_capleft[cargo] = consist_capleft[cargo]
                .wrapping_add(u32::from(v.cargo_cap()).wrapping_sub(remaining));
        }
        current = v.next();
    }
}
/// `GetLoadAmount`: gets the amount of cargo the given vehicle can load in the current tick.
/// This is only about loading speed. The free capacity is ignored.
fn get_load_amount(
    v: VehicleRef,
    l: &Loading,
    vehicle_grf: &crate::newgrf_vehicle::Services,
    shared: &crate::services::Services,
) -> u32 {
    // SAFETY: the static base services outlive this synchronous call.
    let vehicle = unsafe { &*l.vehicle };
    let e = v.get_engine(vehicle);
    let mut load_amount = u32::from(e.info().load_amount());
    /* The default loadamount for mail is 1/4 of the load amount for passengers */
    let air_mail = v.r#type() == VehicleType::VEH_AIRCRAFT
        && !crate::aircraft::is_normal_aircraft(v.subtype());
    if air_mail {
        load_amount = ceil_div(load_amount, 4);
    }
    if shared.settings().gradual_loading() {
        let mut cb_load_amount = crate::newgrf_callbacks::CALLBACK_FAILED;
        if e.get_grf(shared)
            .is_some_and(|file| file.grf_version() >= 8)
        {
            /* Use callback 36 */
            cb_load_amount = crate::newgrf_vehicle::get_vehicle_property(
                vehicle_grf,
                v,
                crate::newgrf_properties::PropertyID::PROP_VEHICLE_LOAD_AMOUNT,
                i32::from(crate::newgrf_callbacks::CALLBACK_FAILED),
                false,
            ) as u16;
        } else if e
            .info()
            .callback_mask()
            .test(crate::newgrf_callbacks::VehicleCallbackMask::LoadAmount)
        {
            /* Use callback 12 */
            cb_load_amount = crate::newgrf_vehicle::get_vehicle_callback(
                vehicle_grf,
                crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_LOAD_AMOUNT,
                0,
                0,
                v.engine_type(),
                Some(v),
                crate::newgrf_spritegroup::RegisterSpan::EMPTY,
            );
        }
        if cb_load_amount != crate::newgrf_callbacks::CALLBACK_FAILED {
            // SAFETY: A callback result comes from the engine's live `NewGRF`, which
            // `e->GetGRF()->grf_version` dereferences untested.
            if unsafe { crate::newgrf::GRFFileRef::of(shared, e.grf_prop().grffile()) }
                .grf_version()
                < 8
            {
                cb_load_amount = gb(u32::from(cb_load_amount), 0, 8) as u16;
            }
            if cb_load_amount >= 0x100 {
                vehicle.unknown_callback_result(
                    e,
                    crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_LOAD_AMOUNT,
                    cb_load_amount,
                );
            } else if cb_load_amount != 0 {
                load_amount = u32::from(cb_load_amount);
            }
        }
    }
    /* Scale load amount the same as capacity */
    if e.info()
        .misc_flags()
        .test(crate::engine_type::EngineMiscFlag::NoDefaultCargoMultiplier)
        && !air_mail
    {
        let multiplier = crate::cargotype::cargo_spec_get(v.cargo_type()).multiplier();
        load_amount = ceil_div(load_amount.wrapping_mul(u32::from(multiplier)), 0x100);
    }
    /* Zero load amount breaks a lot of things. */
    load_amount.max(1)
}
// Call-local native costs live in LoadUnloadStation's stack frame. They never
// alias another loading/reentrant command frame; no owner reference spans calls.
struct RefitContext {
    services: *const crate::vehicle_transactions::refit::Services,
    out: *mut crate::services::CommandCost,
    temporary: *mut crate::services::CommandCost,
}
impl RefitContext {
    fn cost(&self) -> crate::services::Cost<'_> {
        // SAFETY: Native loading entry supplies immutable services and stack slots.
        crate::services::Cost(self.out, unsafe { &*self.services }.common.base.cost)
    }
    /// `Command<CMD_REFIT_VEHICLE>::Do(flags, v->index, cargo_type, 0xFF, true, false, 1)`:
    /// auto-refit and only this vehicle including artic parts.
    fn run(
        &self,
        v: VehicleRef,
        cargo: CargoType,
        flags: DoCommandFlags,
    ) -> crate::vehicle_transactions::refit::Capacity {
        // SAFETY: Loading entry owns native stack costs for this synchronous call;
        // immutable service-table borrows contain no world/vehicle owner borrow.
        let services = unsafe { &*self.services };
        let base = services.common.base;
        let veh_id = v.index();
        crate::command::command_do(
            base.commands,
            self.cost(),
            crate::tile_type::TileIndex::from_base(0),
            flags,
            |flags| unsafe {
                crate::vehicle_transactions::refit::cmd_refit_vehicle(
                    services,
                    self.out,
                    self.temporary,
                    flags,
                    crate::vehicle_transactions::refit::CmdRefitVehicle {
                        veh_id,
                        new_cargo_type: cargo,
                        new_subtype: 0xFF,
                        auto_refit: true,
                        only_this: false,
                        num_vehicles: 1,
                    },
                )
            },
        )
    }
}
/// The tables and native cost slots of one `LoadUnloadStation` entry.
struct LoadingContext<'a> {
    w: &'a World,
    l: &'a Loading,
    refit: &'a RefitContext,
    visits: &'a Visits,
}
impl LoadingContext<'_> {
    /// `st->goods[v->cargo_type].GetOrCreateData().cargo.Reserve(max_move, &v->cargo,
    /// next_station, v->GetCargoTile())`.
    fn reserve(
        &self,
        st: *mut BaseStation,
        v: VehicleRef,
        cargo: VehicleCargo,
        max_move: u32,
        next_station: &[StationID],
    ) {
        let list = GoodsEntry::get_or_create_cargo(goods(st, v.cargo_type()));
        // SAFETY: The station's and the vehicle's live lists and the immutable storage table.
        unsafe {
            StationCargoList::reserve(
                list,
                self.l.storage(),
                max_move,
                cargo.0,
                next_station,
                v.get_cargo_tile(),
            );
        }
    }
}
/// `HandleStationRefit`: refit a vehicle in a station.
fn handle_station_refit(
    v: VehicleRef,
    consist_capleft: &mut CargoArray,
    st: *mut BaseStation,
    next_station: &[StationID],
    mut new_cargo_type: CargoType,
    c: &LoadingContext<'_>,
) {
    let (w, l) = (c.w, c.l);
    let v_start = v.first_engine_part();
    // `IsEmptyAction`: the vehicle is either empty or has only reserved cargo.
    if !iterate_vehicle_parts(v_start, |part| VehicleCargo::of(part).stored_count() == 0) {
        return;
    }
    // SAFETY: The immutable shared and refit tables outlive this entry.
    let (shared, finance) =
        unsafe { (&*w.shared, (*c.refit.services).common.base.commands.finance) };
    let cur_company = (shared.current_company)();
    (finance.set_current_company)(v.owner().base());
    let mut refit_mask = v.get_engine(unsafe { &*l.vehicle }).info().refit_mask();
    /* Remove old capacity from consist capacity and collect refit mask. */
    // `PrepareRefitAction`.
    iterate_vehicle_parts(v_start, |part| {
        let reserved = VehicleCargo::of(part).reserved_count();
        let cargo = usize::from(part.cargo_type().base());
        consist_capleft[cargo] =
            consist_capleft[cargo].wrapping_sub(u32::from(part.cargo_cap()).wrapping_sub(reserved));
        refit_mask |= part.get_engine(unsafe { &*l.vehicle }).info().refit_mask();
        true
    });
    let is_auto_refit = new_cargo_type == CargoType::CARGO_AUTO_REFIT;
    if is_auto_refit {
        /* Get a refittable cargo type with waiting cargo for next_station or StationID::Invalid(). */
        new_cargo_type = v_start.cargo_type();
        for cargo_type in crate::cargotype::SetCargoBitIterator::new(refit_mask) {
            let list = GoodsEntry::cargo(goods(st, cargo_type));
            // SAFETY: The goods entry's live list, null without data; the read ends at once.
            if list.is_null() || !unsafe { (*list).has_cargo_for(next_station) } {
                continue;
            }
            /* Try to find out if auto-refitting would succeed. In case the refit is allowed,
             * the returned refit capacity will be greater than zero. */
            let refit_capacity = c
                .refit
                .run(
                    v_start,
                    cargo_type,
                    DoCommandFlags::from_element(DoCommandFlag::QueryCost),
                )
                .total;
            /* Try to balance different loadable cargoes between parts of the consist, so that
             * all of them can be loaded. Avoid a situation where all vehicles suddenly switch
             * to the first loadable cargo for which there is only one packet. If the capacities
             * are equal refit to the cargo of which most is available. This is important for
             * consists of only a single vehicle as those will generally have a consist_capleft
             * of 0 for all cargoes. */
            let capleft = |cargo: CargoType| consist_capleft[usize::from(cargo.base())];
            if refit_capacity > 0
                && (capleft(cargo_type) < capleft(new_cargo_type)
                    || (capleft(cargo_type) == capleft(new_cargo_type)
                        && GoodsEntry::available_count(goods(st, cargo_type))
                            > GoodsEntry::available_count(goods(st, new_cargo_type))))
            {
                new_cargo_type = cargo_type;
            }
        }
    }
    /* Refit if given a valid cargo. */
    if new_cargo_type < CargoType::NUM_CARGO && new_cargo_type != v_start.cargo_type() {
        /* StationID::Invalid() because in the DT_MANUAL case that's correct and in the DT_(A)SYMMETRIC
         * cases the next hop of the vehicle doesn't really tell us anything if the cargo had been
         * "via any station" before reserving. We rather produce some more "any station" cargo than
         * misrouting it. */
        // `ReturnCargoAction`.
        iterate_vehicle_parts(v_start, |part| {
            let list = GoodsEntry::get_or_create_cargo(goods(st, part.cargo_type()));
            // SAFETY: The vehicle's and the station's live lists and the immutable storage
            // table.
            unsafe {
                VehicleCargoList::return_(
                    VehicleCargo::of(part).0,
                    l.storage(),
                    u32::MAX,
                    list,
                    StationID::Invalid,
                    part.get_cargo_tile(),
                );
            }
            true
        });
        c.refit.run(
            v_start,
            new_cargo_type,
            DoCommandFlags::from_element(DoCommandFlag::Execute),
        );
        let cost = c.refit.cost().get_cost();
        if c.refit.cost().succeeded() {
            let first = v.first();
            first.set_profit_this_year(
                first
                    .profit_this_year()
                    .saturating_sub(cost.wrapping_shl(8)),
            );
        }
    }
    /* Add new capacity to consist capacity and reserve cargo */
    // `FinalizeRefitAction`.
    let do_reserve = is_auto_refit || v.first().current_order().is_full_load();
    iterate_vehicle_parts(v_start, |part| {
        let part_cargo = VehicleCargo::of(part);
        if do_reserve {
            let remaining = part_cargo.remaining_count();
            c.reserve(
                st,
                part,
                part_cargo,
                u32::from(part.cargo_cap()).wrapping_sub(remaining),
                next_station,
            );
        }
        let remaining = part_cargo.remaining_count();
        let cargo = usize::from(part.cargo_type().base());
        consist_capleft[cargo] = consist_capleft[cargo]
            .wrapping_add(u32::from(part.cargo_cap()).wrapping_sub(remaining));
        true
    });
    (finance.set_current_company)(cur_company);
}
/// `LoadUnloadVehicle`'s loading indicator: `ShowFillingPercent` above the front when it has
/// none (`front->fill_percent_te_id == INVALID_TE_ID`), storing the new ID, else
/// `UpdateFillingPercent` of the one it has.
fn show_or_update_filling_percent(
    front: VehicleRef,
    percent: u8,
    colour: crate::strings_type::StringID,
    l: &Loading,
) {
    let te_id = front.fill_percent_te_id_address();
    // SAFETY: The live front's field, read and written with no call between the access and
    // the native leaf that reads or replaces it.
    if unsafe { te_id.read() } == crate::texteff::INVALID_TE_ID {
        let id = (l.show_filling_percent)(
            front.x_pos(),
            front.y_pos(),
            front.z_pos() + 20,
            percent,
            colour.base(),
        );
        // SAFETY: As above; the leaf does not move the vehicle.
        unsafe { te_id.write(id) };
    } else {
        // SAFETY: As above.
        (l.update_filling_percent)(unsafe { te_id.read() }, percent, colour.base());
    }
}
/// `PrepareUnload`: prepare the vehicle to be unloaded.
#[expect(
    unsafe_code,
    reason = "stages the live vehicles' lists over the station's entries"
)]
pub(crate) fn prepare_unload(front_v: VehicleRef, w: &World, l: &Loading) {
    let curr_station = Station::get(w.shared(), front_v.last_station_visited());
    // SAFETY: `Station::get` returned a live station, and no queue node is borrowed here.
    unsafe {
        loading_vehicles_push_back(curr_station, front_v.0.as_ptr());
    }
    /* At this moment loading cannot be finished */
    front_v.set_vehicle_flag(VehicleFlag::LoadingFinished, false);
    /* Start unloading at the first possible moment */
    front_v.set_load_unload_ticks(1);
    native_assert!(front_v.cargo_payment().is_null());
    /* One CargoPayment per vehicle and the vehicle limit equals the
     * limit in number of CargoPayments. Can't go wrong. */
    const {
        assert!(
            crate::economy_type::CargoPaymentID::End.base()
                == crate::vehicle_type::VehicleID::End.base(),
            "CargoPaymentPool::MAX_SIZE == VehiclePool::MAX_SIZE"
        );
    }
    native_assert!(CARGO_PAYMENT_POOL.can_allocate(1));
    let payment = CargoPayment::create(l.storage().shared(), front_v);
    front_v.set_cargo_payment(payment);
    let next_station = get_next_stopping_station(front_v);
    if !has_orders(front_v) || front_v.current_order().unload_type() != OrderUnloadType::NoUnload {
        let mut current = Some(front_v);
        while let Some(v) = current {
            let cargo_type = v.cargo_type();
            let cargo = VehicleCargo::of(v);
            if u32::from(v.cargo_cap()) > 0 && cargo.total_count() > 0 {
                let ge = goods(curr_station, cargo_type);
                // SAFETY: The station's live Rust-owned goods fields, the vehicle's live list
                // and the payment created above.
                unsafe {
                    VehicleCargoList::stage(
                        cargo.0,
                        l.storage(),
                        &crate::cargo_storage::StageArgs {
                            accepted: GoodsEntry::status(ge).test(GoodsState::Acceptance),
                            current_station: front_v.last_station_visited(),
                            next_station: &next_station,
                            unload_type: front_v.current_order().unload_type(),
                            ge,
                            cargo: cargo_type,
                            payment,
                            current_tile: v.get_cargo_tile(),
                        },
                    );
                }
                if cargo.unload_count() > 0 {
                    v.set_vehicle_flag(VehicleFlag::CargoUnloading, true);
                }
            }
            current = v.next();
        }
    }
}
/// `UpdateLoadUnloadTicks`: update the vehicle's `load_unload_ticks`, the time it will wait
/// until it tries to load or unload again. Adjust for overhang of trains and set it at least
/// to 1.
fn update_load_unload_ticks(
    front: VehicleRef,
    st: *mut BaseStation,
    mut ticks: i32,
    w: &World,
    l: &Loading,
) {
    if front.r#type() == VehicleType::VEH_TRAIN && (l.station_length_penalty)() {
        /* Each platform tile is worth 2 rail vehicles. */
        let cached_length = u32::from(front.get_ground_vehicle_cache().cached_total_length());
        let tile = front.tile();
        // SAFETY: The loading entry keeps the immutable shared services live.
        let world = crate::map_func::World::new(unsafe { &*w.shared });
        let length = crate::station::get_platform_length(&world, st, tile);
        let overhang = cached_length.wrapping_sub(length.wrapping_mul(TILE_SIZE)) as i32;
        if overhang > 0 {
            ticks = ticks.wrapping_shl(1);
            ticks = ticks.wrapping_add(overhang.wrapping_mul(ticks) / 8);
        }
    }
    /* Always wait at least 1, otherwise we'll wait 'infinitively' long. */
    front.set_load_unload_ticks(ticks.max(1) as u16);
}
/// `LoadUnloadVehicle`: loads/unload the vehicle if possible.
// Preserve complete loading control at the source observation points.
#[allow(clippy::too_many_lines)]
unsafe fn load_unload_vehicle(front: VehicleRef, c: &LoadingContext<'_>) {
    let (w, l) = (c.w, c.l);
    let map = crate::map_func::World::new(unsafe { &*w.shared });
    if map.types.assertions() {
        native_check!(front.current_order().get_type() == crate::order_type::OrderType::OT_LOADING);
    }

    // SAFETY: The immutable shared vehicle table outlives this entry.
    let vehicle = unsafe { &*l.vehicle };
    // SAFETY: The loading entry's links table holds the process-wide vehicle table.
    let vehicle_grf = unsafe { &*c.visits.links.vehicle_resolver };
    let st = Station::get(w.shared(), front.last_station_visited());
    let next_station = get_next_stopping_station(front);
    let next_station = next_station.as_slice();
    // The front's order and the settings, read in place where the original reads them.
    let order = front.current_order();
    // SAFETY: The immutable shared table outlives the entry.
    let settings = unsafe { &*w.shared }.settings();
    let use_autorefit = order.is_refit() && order.refit_cargo() == CargoType::CARGO_AUTO_REFIT;
    let mut consist_capleft: CargoArray = [0; CargoType::NUM_CARGO.base() as usize];
    if if settings.improved_load() && use_autorefit {
        front.cargo_payment().is_null()
    } else {
        order.is_full_load()
    } {
        if order.is_full_load() {
            crate::witness::hit(crate::witness::STATION_FULL_LOAD_RESERVE);
        }
        reserve_consist(
            st,
            front,
            (use_autorefit && front.load_unload_ticks() != 0).then_some(&mut consist_capleft),
            next_station,
            c,
        );
    }
    /* We have not waited enough time till the next round of loading/unloading */
    if front.load_unload_ticks() != 0 {
        return;
    }
    if front.r#type() == VehicleType::VEH_TRAIN && {
        let tile = front.tile();
        let world = crate::map_func::World::new(unsafe { &*w.shared });
        !world.is_tile_type(tile, crate::tile_type::TileType::MP_STATION)
            || world.get_station_index(tile) != base_station_base::index(st)
    } {
        /* The train reversed in the station. Take the "easy" way
         * out and let the train just leave as it always did. */
        front.set_vehicle_flag(VehicleFlag::LoadingFinished, true);
        front.set_load_unload_ticks(1);
        return;
    }
    let mut new_load_unload_ticks = 0_i32;
    let mut dirty_vehicle = false;
    let mut dirty_station = false;
    let mut completely_emptied = true;
    let mut anything_unloaded = false;
    let mut anything_loaded = false;
    let mut full_load_amount = 0_u64;
    let mut cargo_not_full = 0_u64;
    let mut cargo_full = 0_u64;
    let mut reservation_left = 0_u64;
    front.set_cur_speed(0);
    let payment = front.cargo_payment();
    let mut artic_part = 0_u32; // Articulated part we are currently trying to load. (not counting parts without capacity)
    let mut current = Some(front);
    while let Some(v) = current {
        if v == front
            || !v
                .previous()
                .expect("non-front consist vehicle has a previous part")
                .has_articulated_part()
        {
            artic_part = 0;
        }
        if v.cargo_cap() == 0 {
            current = v.next();
            continue;
        }
        artic_part = artic_part.wrapping_add(1);
        let v_cargo = VehicleCargo::of(v);
        let mut cargo = v.cargo_type();
        let mut ge = goods(st, cargo);
        if v.vehicle_flags().test(VehicleFlag::CargoUnloading)
            && order.unload_type() != OrderUnloadType::NoUnload
        {
            let cargo_count = v_cargo.unload_count();
            let mut amount_unloaded = if settings.gradual_loading() {
                if cargo_count > 0 {
                    crate::witness::hit(crate::witness::STATION_GRADUAL_UNLOAD);
                }
                cargo_count.min(get_load_amount(v, l, vehicle_grf, unsafe { &*w.shared }))
            } else {
                cargo_count
            };
            if !GoodsEntry::status(ge).test(GoodsState::Acceptance)
                && v_cargo.action_count(MoveToAction::MTA_DELIVER) > 0
            {
                crate::witness::hit(crate::witness::STATION_REJECTED_DELIVERY);
                /* The station does not accept our goods anymore. */
                if order.unload_type() == OrderUnloadType::Transfer
                    || order.unload_type() == OrderUnloadType::Unload
                {
                    /* Transfer instead of delivering. */
                    v_cargo.reassign(
                        l,
                        MoveToAction::MTA_DELIVER,
                        MoveToAction::MTA_TRANSFER,
                        v_cargo.action_count(MoveToAction::MTA_DELIVER),
                    );
                } else {
                    let new_remaining = v_cargo
                        .remaining_count()
                        .wrapping_add(v_cargo.action_count(MoveToAction::MTA_DELIVER));
                    let cargo_cap = u32::from(v.cargo_cap());
                    if cargo_cap < new_remaining {
                        /* Return some of the reserved cargo to not overload the vehicle. */
                        let list = GoodsEntry::get_or_create_cargo(ge);
                        // SAFETY: The vehicle's and the station's live lists.
                        unsafe {
                            VehicleCargoList::return_(
                                v_cargo.0,
                                l.storage(),
                                new_remaining - cargo_cap,
                                list,
                                StationID::Invalid,
                                v.get_cargo_tile(),
                            );
                        }
                    }
                    /* Keep instead of delivering. This may lead to no cargo being unloaded, so ...*/
                    v_cargo.reassign(
                        l,
                        MoveToAction::MTA_DELIVER,
                        MoveToAction::MTA_KEEP,
                        v_cargo.action_count(MoveToAction::MTA_DELIVER),
                    );
                    /* ... say we unloaded something, otherwise we'll think we didn't unload
                     * something and we didn't load something, so we must be finished
                     * at this station. Setting the unloaded means that we will get a
                     * retry for loading in the next cycle. */
                    anything_unloaded = true;
                }
            }
            if v_cargo.action_count(MoveToAction::MTA_TRANSFER) > 0 {
                /* Mark the station dirty if we transfer, but not if we only deliver. */
                dirty_station = true;
                if !goods_entry::has_rating(GoodsEntry::status(ge)) {
                    /* Upon transferring cargo, make sure the station has a rating. Fake a pickup for the
                     * first unload to prevent the cargo from quickly decaying after the initial drop. */
                    // SAFETY: The module's contract; a field-sized store.
                    unsafe { (&raw mut (*ge).time_since_pickup).write(0) };
                    let mut status = GoodsEntry::status(ge);
                    status.set(GoodsState::Rating);
                    set_goods_status(ge, status);
                }
            }
            crate::witness::hit(crate::witness::STATION_UNLOAD_CARGO);
            if map.types.assertions() {
                native_check!(!payment.is_null());
            }
            let list = GoodsEntry::get_or_create_cargo(ge);
            // SAFETY: The vehicle's and the station's live lists and the vehicle's payment.
            amount_unloaded = unsafe {
                VehicleCargoList::unload(
                    v_cargo.0,
                    l.storage(),
                    amount_unloaded,
                    list,
                    cargo,
                    payment,
                    v.get_cargo_tile(),
                )
            };
            let remaining = v_cargo.unload_count() > 0;
            if amount_unloaded > 0 {
                dirty_vehicle = true;
                anything_unloaded = true;
                new_load_unload_ticks = new_load_unload_ticks.wrapping_add(amount_unloaded as i32);
                /* Deliver goods to the station */
                // SAFETY: The module's contract: the live, serialized station record; a field-sized store.
                unsafe {
                    (&raw mut (*st).members.time_since_unload).write(0);
                }
            }
            if settings.gradual_loading() && remaining {
                completely_emptied = false;
            } else {
                /* We have finished unloading (cargo count == 0) */
                v.set_vehicle_flag(VehicleFlag::CargoUnloading, false);
            }
            current = v.next();
            continue;
        }
        /* Do not pick up goods when we have no-load set or loading is stopped. */
        if order.load_type() == OrderLoadType::NoLoad
            || front.vehicle_flags().test(VehicleFlag::StopLoading)
        {
            current = v.next();
            continue;
        }
        /* This order has a refit, if this is the first vehicle part carrying cargo and the whole vehicle is empty, try refitting. */
        if order.is_refit() && artic_part == 1 {
            handle_station_refit(
                v,
                &mut consist_capleft,
                st,
                next_station,
                order.refit_cargo(),
                c,
            );
            cargo = v.cargo_type();
            ge = goods(st, cargo);
        }
        /* As we're loading here the following link can carry the full capacity of the vehicle. */
        v.set_refit_cap(v.cargo_cap());
        /* update stats */
        let t = match front.r#type() {
            VehicleType::VEH_TRAIN | VehicleType::VEH_SHIP => i32::from(front.cached_max_speed()),
            VehicleType::VEH_ROAD => i32::from(front.cached_max_speed()) / 2,
            VehicleType::VEH_AIRCRAFT => {
                // Convert to old units.
                crate::aircraft::speed_old_units(u32::from(front.cached_max_speed())) as i32
            }
            _ => crate::services_assert::not_reached(),
        };
        /* if last speed is 0, we treat that as if no vehicle has ever visited the station. */
        unsafe {
            (&raw mut (*ge).last_speed).write(clamp_to_u8(i64::from(t)));
        }
        let age = (crate::timer_game_common::calendar_year() - front.build_year()).base();
        unsafe {
            (&raw mut (*ge).last_age).write(clamp_to_u8(i64::from(age)));
        }
        if map.types.assertions() {
            native_check!(u32::from(v.cargo_cap()) >= v_cargo.stored_count());
        }
        /* Capacity available for loading more cargo. */
        let mut cap_left = u32::from(v.cargo_cap()).wrapping_sub(v_cargo.stored_count());
        if cap_left > 0 {
            /* If vehicle can load cargo, reset time_since_pickup. */
            unsafe {
                (&raw mut (*ge).time_since_pickup).write(0);
            }
            /* If there's goods waiting at the station, and the vehicle
             * has capacity for it, load it on the vehicle. */
            if (v_cargo.action_count(MoveToAction::MTA_LOAD) > 0
                || GoodsEntry::available_count(ge) > 0)
                && may_load_under_exclusive_rights(st, v)
            {
                if v_cargo.stored_count() == 0 {
                    crate::newgrf_vehicle::trigger_vehicle_randomisation(
                        vehicle.newgrf(),
                        v,
                        crate::vehicle_type::VehicleRandomTrigger::NewCargo,
                    );
                }
                if settings.gradual_loading() {
                    cap_left =
                        cap_left.min(get_load_amount(v, l, vehicle_grf, unsafe { &*w.shared }));
                }
                let list = GoodsEntry::get_or_create_cargo(ge);
                // SAFETY: The station's and the vehicle's live lists.
                let loaded = unsafe {
                    StationCargoList::load(
                        list,
                        l.storage(),
                        cap_left,
                        v_cargo.0,
                        next_station,
                        v.get_cargo_tile(),
                    )
                };
                if v_cargo.action_count(MoveToAction::MTA_LOAD) > 0 {
                    /* Remember if there are reservations left so that we don't stop
                     * loading before they're loaded. */
                    set_bit64(&mut reservation_left, cargo.base());
                }
                /* Store whether the maximum possible load amount was loaded or not.*/
                if loaded == cap_left {
                    set_bit64(&mut full_load_amount, cargo.base());
                } else {
                    clr_bit64(&mut full_load_amount, cargo.base());
                }
                /* TODO: Regarding this, when we do gradual loading, we
                 * should first unload all vehicles and then start
                 * loading them. Since this will cause
                 * VEHICLE_TRIGGER_EMPTY to be called at the time when
                 * the whole vehicle chain is really totally empty, the
                 * completely_emptied assignment can then be safely
                 * removed; that's how TTDPatch behaves too. --pasky */
                if loaded > 0 {
                    completely_emptied = false;
                    anything_loaded = true;
                    // SAFETY: The module's contract: the live, serialized station record; field-sized stores.
                    unsafe {
                        (&raw mut (*st).members.time_since_load).write(0);
                        (&raw mut (*st).members.last_vehicle_type)
                            .write(v.r#type().to_underlying());
                    }
                    // SAFETY: The list the load used, which is live; the read ends at once.
                    if unsafe { (*list).total_count() } == 0 {
                        let xy = base_station_base::xy(st);
                        crate::newgrf_station::trigger_station_randomisation(
                            st,
                            xy,
                            StationRandomTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_station::trigger_station_animation(
                            st,
                            xy,
                            StationAnimationTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_airport::trigger_airport_animation(
                            st,
                            AirportAnimationTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_roadstop::trigger_road_stop_randomisation(
                            st,
                            xy,
                            StationRandomTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_roadstop::trigger_road_stop_animation(
                            st,
                            xy,
                            StationAnimationTrigger::CargoTaken,
                            cargo,
                        );
                    }
                    new_load_unload_ticks = new_load_unload_ticks.wrapping_add(loaded as i32);
                    dirty_vehicle = true;
                    dirty_station = true;
                }
            }
        }
        if v_cargo.stored_count() >= u32::from(v.cargo_cap()) {
            set_bit64(&mut cargo_full, cargo.base());
        } else {
            set_bit64(&mut cargo_not_full, cargo.base());
        }
        current = v.next();
    }
    if anything_loaded || anything_unloaded {
        if front.r#type() == VehicleType::VEH_TRAIN {
            crate::newgrf_station::trigger_station_randomisation(
                st,
                front.tile(),
                StationRandomTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
            crate::newgrf_station::trigger_station_animation(
                st,
                front.tile(),
                StationAnimationTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
        } else if front.r#type() == VehicleType::VEH_ROAD {
            crate::newgrf_roadstop::trigger_road_stop_randomisation(
                st,
                front.tile(),
                StationRandomTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
            crate::newgrf_roadstop::trigger_road_stop_animation(
                st,
                front.tile(),
                StationAnimationTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
        }
    }
    /* Only set completely_emptied, if we just unloaded all remaining cargo */
    completely_emptied &= anything_unloaded;
    if !anything_unloaded {
        // SAFETY: The front's payment, null or live, not read after.
        unsafe { CargoPayment::delete(payment, l.storage().payment()) };
    }
    front.set_vehicle_flag(VehicleFlag::StopLoading, false);
    if anything_loaded || anything_unloaded {
        if settings.gradual_loading() {
            /* The time it takes to load one 'slice' of cargo or passengers depends
             * on the vehicle type - the values here are those found in TTDPatch */
            const GRADUAL_LOADING_WAIT_TIME: [i32; 4] = [40, 20, 10, 20];
            new_load_unload_ticks =
                GRADUAL_LOADING_WAIT_TIME[usize::from(front.r#type().to_underlying())];
        }
        /* We loaded less cargo than possible for all cargo types and it's not full
         * load and we're not supposed to wait any longer: stop loading. */
        if !anything_unloaded
            && full_load_amount == 0
            && reservation_left == 0
            && !order.is_full_load()
            && front.current_order_time()
                >= i32::from(order.timetabled_wait())
                    .wrapping_sub(front.lateness_counter())
                    .max(0)
        {
            front.set_vehicle_flag(VehicleFlag::StopLoading, true);
        }
        update_load_unload_ticks(front, st, new_load_unload_ticks, w, l);
    } else {
        update_load_unload_ticks(front, st, 20, w, l); // We need the ticks for link refreshing.
        let mut finished_loading = true;
        if order.is_full_load() {
            if order.load_type() == OrderLoadType::FullLoadAny {
                /* if the aircraft carries passengers and is NOT full, then
                 * continue loading, no matter how much mail is in */
                if (front.r#type() == VehicleType::VEH_AIRCRAFT
                    && is_cargo_in_class(
                        front.cargo_type(),
                        CargoClasses::from_element(CargoClass::Passengers),
                    )
                    && u32::from(front.cargo_cap()) > VehicleCargo::of(front).stored_count())
                    || (cargo_not_full != 0 && (cargo_full & !cargo_not_full) == 0)
                // There are still non-full cargoes
                {
                    finished_loading = false;
                }
            } else if cargo_not_full != 0 {
                finished_loading = false;
            }
            /* Refresh next hop stats if we're full loading to make the links
             * known to the distribution algorithm and allow cargo to be sent
             * along them. Otherwise the vehicle could wait for cargo
             * indefinitely if it hasn't visited the other links yet, or if the
             * links die while it's loading. */
            if !finished_loading {
                refresh_links(front, true, true, c.visits);
            }
        }
        front.set_vehicle_flag(VehicleFlag::LoadingFinished, finished_loading);
    }
    /* Calculate the loading indicator fill percent and display
     * In the Game Menu do not display indicators
     * If _settings_client.gui.loading_indicators == 2, show indicators (bool can be promoted to int as 0 or 1 - results in 2 > 0,1 )
     * if _settings_client.gui.loading_indicators == 1, _local_company must be the owner or must be a spectator to show ind., so 1 > 0
     * if _settings_client.gui.loading_indicators == 0, do not display indicators ... 0 is never greater than anything
     */
    // SAFETY: The immutable shared table outlives the entry.
    let shared = unsafe { &*w.shared };
    if crate::session::game_mode() != crate::openttd::GameMode::GM_MENU && {
        let local_company = CompanyID::from_base((shared.local_company)());
        shared.settings().loading_indicators()
            > u8::from(
                front.owner() != local_company && local_company != CompanyID::COMPANY_SPECTATOR,
            )
    } {
        let mut percent_up_down = STR_NULL;
        let percent =
            crate::vehicle::visits::percent_filled(front, Some(&mut percent_up_down), c.visits);
        show_or_update_filling_percent(front, percent, percent_up_down, l);
    }
    if completely_emptied {
        /* Make sure the vehicle is marked dirty, since we need to update the NewGRF
         * properties such as weight, power and TE whenever the trigger runs. */
        dirty_vehicle = true;
        crate::newgrf_vehicle::trigger_vehicle_randomisation(
            vehicle.newgrf(),
            front,
            crate::vehicle_type::VehicleRandomTrigger::Empty,
        );
    }
    if dirty_vehicle {
        set_window_dirty(
            get_window_class_for_vehicle_type(front.r#type()),
            WindowNumber::from(front.owner()),
        );
        let vehicles = unsafe { &*l.vehicle };
        let index = front.index();
        set_window_dirty(WindowClass::WC_VEHICLE_DETAILS, WindowNumber::from(index));
        crate::vehicle_base::mark_dirty(front, vehicles.scheduler());
    }
    if dirty_station {
        crate::station_base::mark_tiles_dirty(w.shared(), st, true);
        set_window_dirty(
            WindowClass::WC_STATION_VIEW,
            WindowNumber::from(base_station_base::index(st)),
        );
        set_window_dirty(
            WindowClass::WC_STATION_LIST,
            WindowNumber::from(base_station_base::owner(st)),
        );
    }
}
/// `LoadUnloadStation`: load/unload the vehicles in this station according to the order
/// they entered.
// The empty-queue check stays inlined at the scheduler, before loading-table setup.
#[inline]
pub(crate) unsafe fn load_unload_station(
    st: *mut BaseStation,
    world: *const World,
    loading: *const Loading,
    visits: *const Visits,
    out: *mut crate::services::CommandCost,
    temporary: *mut crate::services::CommandCost,
) {
    /* No vehicle is here... */
    // C++ supplies the queue owner directly: no callback precedes the empty
    // queue check, and the queue station is not the vehicles' loading station.
    let node = unsafe { loading_vehicles_begin(st) };
    if node.is_null() {
        return;
    }
    let refit = RefitContext {
        services: unsafe { &*visits }.refit,
        out,
        temporary,
    };
    let c = LoadingContext {
        w: unsafe { &*world },
        l: unsafe { &*loading },
        refit: &refit,
        visits: unsafe { &*visits },
    };
    // SAFETY: The first queue node and immutable tables are live for the same
    // synchronous load. The helper retains the original live-next traversal.
    unsafe { load_unload_station_queue(st, node, &c) };
}
/// Temporary adapter for `vehicle/scheduler.rs`, held by #853; delegates to
/// `load_unload_station`.
pub(crate) unsafe fn load_station(
    st: *mut BaseStation,
    world: *const World,
    loading: *const Loading,
    visits: *const Visits,
    out: *mut crate::services::CommandCost,
    temporary: *mut crate::services::CommandCost,
) {
    unsafe { load_unload_station(st, world, loading, visits, out, temporary) };
}

/// `LoadUnloadStation` after its empty-queue check.
// Out of line so the empty-queue check above stays inlined at the scheduler.
#[inline(never)]
unsafe fn load_unload_station_queue(
    st: *mut BaseStation,
    mut node: *mut QueueEntry,
    c: &LoadingContext<'_>,
) {
    let l = c.l;
    let map = crate::map_func::World::new(unsafe { &*c.w.shared });
    let mut last_loading = None;
    /* Check if anything will be loaded at all. Otherwise we don't need to reserve either. */
    while !node.is_null() {
        let v = VehicleRef::of(unsafe { loading_vehicles_value(node) });
        if !v.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) {
            if map.types.assertions() {
                native_check!(v.load_unload_ticks() != 0);
            }
            let ticks = v.load_unload_ticks().wrapping_sub(1);
            v.set_load_unload_ticks(ticks);
            if ticks == 0 {
                last_loading = Some(v);
            }
        }
        node = unsafe { loading_vehicles_next(node) };
    }
    /* We only need to reserve and load/unload up to the last loading vehicle.
     * Anything else will be forgotten anyway after returning from this function.
     *
     * Especially this means we do _not_ need to reserve cargo for a single
     * consist in a station which is not allowed to load yet because its
     * load_unload_ticks is still not 0.
     */
    if last_loading.is_none() {
        return;
    }
    node = unsafe { loading_vehicles_begin(st) };
    while !node.is_null() {
        let v = VehicleRef::of(unsafe { loading_vehicles_value(node) });
        if !v.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) {
            unsafe {
                load_unload_vehicle(v, c);
            }
        }
        if Some(v) == last_loading {
            break;
        }
        node = unsafe { loading_vehicles_next(node) };
    }
    /* Call the production machinery of industries */
    crate::cargo_payment::trigger_industry_production_of_deliveries(l.storage().payment());
}

/// `ModifyStationRatingAround`'s per-station update: change the rating of every goods entry
/// with any status by `amount`.
pub(crate) unsafe fn modify_rating(st: *mut BaseStation, amount: i32) {
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let ge = goods(st, cargo);
        if GoodsEntry::status(ge).any() {
            unsafe {
                (&raw mut (*ge).rating)
                    .write(clamp_to_u8(i64::from((*ge).rating) + i64::from(amount)));
            }
        }
    }
}

/// Test access to the goods and the queue of a live station record.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{BaseStation, VehicleRecord, goods};
    use crate::base_station_base;
    use crate::cargo_storage::StationCargoList;
    use crate::cargo_type::CargoType;
    use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket};
    use crate::station_base::GoodsEntry;
    use crate::station_base::goods_entry::{State, States};
    use crate::station_type::StationID;
    use crate::tile_type::TileIndex;

    /// Give cargo 0 the rating `rating`.
    #[expect(unsafe_code, reason = "field-sized stores to the test's station")]
    pub(crate) fn rate(st: *mut BaseStation, rating: u8) {
        let mut status = States::from_base(0);
        status.set(State::Rating);
        // SAFETY: The test's live station; field-sized stores.
        unsafe {
            (*st).members.goods[0].status = status;
            (*st).members.goods[0].rating = rating;
        }
    }

    /// The rating of cargo 0.
    #[expect(unsafe_code, reason = "a field-sized load of the test's station")]
    pub(crate) fn rating(st: *const BaseStation) -> u8 {
        // SAFETY: The test's live station; a field-sized load.
        unsafe { (*st).members.goods[0].rating }
    }

    /// `SetBit(st->always_accepted, cargo)`.
    #[expect(unsafe_code, reason = "a field-sized store to the test's station")]
    pub(crate) fn always_accept(st: *mut BaseStation, cargo: CargoType) {
        // SAFETY: The test's live station; field-sized accesses.
        unsafe {
            let always = &raw mut (*st).members.always_accepted;
            let mut set = always.read();
            set.set_bit(cargo);
            always.write(set);
        }
    }

    /// Set or reset `GoodsEntry::State::Acceptance` of `cargo` at `st`.
    #[expect(unsafe_code, reason = "a field-sized store to the test's station")]
    pub(crate) fn accept(st: *mut BaseStation, cargo: CargoType, accepted: bool) {
        // SAFETY: The test's live station; field-sized accesses.
        unsafe {
            let status = &raw mut (*goods(st, cargo)).status;
            let mut changed = status.read();
            if accepted {
                changed.set(State::Acceptance);
            } else {
                changed.reset(State::Acceptance);
            }
            status.write(changed);
        }
    }

    /// Append a packet of `count` pieces, first loaded at `st`, to the cargo that waits there for
    /// `next`; returns it.
    #[expect(unsafe_code, reason = "appends to the test's station")]
    pub(crate) fn store_cargo(
        st: *mut BaseStation,
        cargo: CargoType,
        count: u16,
        next: StationID,
    ) -> *mut CargoPacket {
        assert!(CARGOPACKET_POOL.can_allocate(1));
        let packet = CargoPacket::create_loaded(
            &crate::test_tables::SHARED,
            count,
            0,
            base_station_base::index(st),
            TileIndex::INVALID_TILE,
            0,
        );
        // SAFETY: The test's live station takes the packet just made, which no list holds.
        unsafe {
            StationCargoList::append(
                GoodsEntry::get_or_create_cargo(goods(st, cargo)),
                packet,
                next,
            );
        }
        packet
    }

    /// Delete the packets and flows of `cargo` at `st`.
    #[expect(unsafe_code, reason = "frees the entry's data")]
    pub(crate) fn clear_cargo(st: *mut BaseStation, cargo: CargoType) {
        // SAFETY: The test's live entry, whose lists nothing uses any more.
        unsafe { GoodsEntry::clear_data(goods(st, cargo)) };
    }

    /// `st->loading_vehicles.push_back(vehicle)`.
    #[expect(unsafe_code, reason = "appends to the test's station")]
    pub(crate) fn queue(st: *mut BaseStation, vehicle: *mut VehicleRecord) {
        // SAFETY: The test's live station; the entry only carries the record's address.
        unsafe { super::loading_vehicles_push_back(st, vehicle) };
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationServices" ["probe"] => World {
        graphs,
        environment,
        delete_station,

        shared,
    };
    "OpenTTDStationLinks" ["probe"] => Links {
        graphs,
        station_resolver, vehicle_resolver,
    };
    "OpenTTDStationLoading" ["probe"] => Loading {
        show_filling_percent,
        station_length_penalty,
        update_filling_percent,
        vehicle,
    };
}

#[cfg(test)]
mod tests {
    use super::{load_unload_station, loading_vehicles_size};
    use crate::base_consist::{VehicleFlag, VehicleFlags};
    use crate::base_station_base::BaseStation;
    use crate::cargo_payment::CargoPayment;
    use crate::cargo_storage::VehicleCargoList;
    use crate::cargo_type::CargoType;
    use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket, MoveToAction};
    use crate::station_base::GoodsEntry;
    use crate::station_type::StationID;
    use crate::texteff::TextEffectID;
    use crate::vehicle::VehicleRef;
    use crate::vehicle_base::VehicleRecord;
    use crate::vehicle_type::VehicleType;
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};

    /// One indicator leaf call: `Show(x, y, z, percent, colour)` or
    /// `Update(te_id, percent, colour)`.
    #[derive(Debug, PartialEq)]
    enum Indicator {
        Show(i32, i32, i32, u8, u32),
        Update(TextEffectID, u8, u32),
    }
    thread_local! {
        static CALLS: RefCell<Vec<Indicator>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn show_filling_percent(x: i32, y: i32, z: i32, percent: u8, colour: u32) -> u16 {
        CALLS.with(|c| {
            c.borrow_mut()
                .push(Indicator::Show(x, y, z, percent, colour));
        });
        77
    }
    extern "C" fn update_filling_percent(te_id: TextEffectID, percent: u8, colour: u32) {
        CALLS.with(|c| {
            c.borrow_mut()
                .push(Indicator::Update(te_id, percent, colour));
        });
    }

    /// `LoadUnloadVehicle`'s indicator: a front with no text effect shows one 20 units above
    /// its position and stores the returned ID in `fill_percent_te_id`; the next call updates
    /// that ID instead of showing another.
    #[test]
    fn loading_indicator_shows_once_then_updates() {
        let l = super::Loading {
            show_filling_percent,
            update_filling_percent,
            ..crate::test_tables::STATION_LOADING
        };
        let record = crate::vehicle_base::VehicleRecord::new(
            null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        );
        // SAFETY: The record allocated above, released at the end of the test.
        unsafe { ((*record).x_pos, (*record).y_pos, (*record).z_pos) = (11, 22, 33) };
        let front = VehicleRef::of(record);
        let colour = crate::table::strings::STR_PERCENT_UP;
        super::show_or_update_filling_percent(front, 40, colour, &l);
        // SAFETY: The live record's field.
        assert_eq!(unsafe { front.fill_percent_te_id_address().read() }, 77);
        super::show_or_update_filling_percent(front, 60, colour, &l);
        assert_eq!(
            CALLS.with(RefCell::take),
            [
                Indicator::Show(11, 22, 53, 40, colour.base()),
                Indicator::Update(77, 60, colour.base()),
            ]
        );
        // SAFETY: Released once.
        unsafe { crate::vehicle_base::VehicleRecord::delete(record) };
    }

    /// `LoadUnloadStation` returns at its empty-queue check before it reaches any table: every
    /// table here is null, so a service call or table read before that return faults.
    #[test]
    fn empty_station_reaches_no_service() {
        let st = &raw mut *Box::<BaseStation>::default();
        // SAFETY: `st` is a live record; the empty queue returns before any table is read.
        unsafe {
            load_unload_station(st, null(), null(), null(), null_mut(), null_mut());
            assert_eq!(loading_vehicles_size(st), 0);
        }
    }

    /// `PrepareUnload` at a station whose goods entry has no data: the vehicle joins the queue
    /// and starts unloading at the first moment, and its one packet, which nothing accepts, is
    /// kept. The entry stays without data.
    #[test]
    fn prepare_unload_keeps_cargo_a_station_without_goods_data_does_not_accept() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = StationID::from_base(0);
        let (station_pool, st) =
            crate::test_kit::TestStations::one(id, |st| super::fixture::rate(st, 1));
        let shared = crate::services::Services {
            station_pool,
            ..crate::test_tables::SHARED
        };
        let storage = crate::cargo_storage::Services {
            shared: &raw const shared,
            ..crate::test_tables::CARGO_STORAGE
        };
        let w = super::World {
            shared: &raw const shared,
            ..crate::test_tables::STATION_WORLD
        };
        let l = super::Loading {
            cargo: &raw const storage,
            ..crate::test_tables::STATION_LOADING
        };
        // The new record has no order list, so there is no next station.
        let record = VehicleRecord::new(null_mut(), VehicleType::VEH_ROAD);
        let front = VehicleRef::of(record);
        front.set_last_station_visited(id);
        front.set_vehicle_flag(VehicleFlag::LoadingFinished, true);
        front.set_vehicle_flag(VehicleFlag::StopLoading, true);
        front.set_cargo_type(CargoType::from_base(0));
        front.set_cargo_cap(1);
        assert!(CARGOPACKET_POOL.can_allocate(1));
        let packet = CargoPacket::create_loaded(
            &shared,
            1,
            0,
            StationID::Invalid,
            crate::tile_type::TileIndex::INVALID_TILE,
            0,
        );
        let cargo = super::VehicleCargo::of(front).0;
        // SAFETY: The record's live list takes the packet created above.
        unsafe { VehicleCargoList::append(cargo, packet, MoveToAction::MTA_KEEP) };

        super::prepare_unload(front, &w, &l);

        assert_eq!(front.load_unload_ticks(), 1);
        let flags = VehicleFlags::from_base(0).set(VehicleFlag::StopLoading);
        assert_eq!(front.vehicle_flags().base(), flags.base());
        // SAFETY: The live list, payment, station and queue of this test; no borrow outlives
        // its statement, and each allocation is freed once.
        unsafe {
            assert_eq!((*cargo).total_count(), 1);
            assert_eq!((*cargo).action_count(MoveToAction::MTA_KEEP), 1);
            let payment = front.cargo_payment();
            assert_eq!((*payment).front, record);
            CargoPayment::delete(payment, &crate::test_tables::CARGO);
            assert!(front.cargo_payment().is_null());
            assert!(!GoodsEntry::has_data(super::goods(
                st,
                CargoType::from_base(0)
            )));
            assert_eq!(loading_vehicles_size(st), 1);
            assert_eq!(
                super::loading_vehicles_value(super::loading_vehicles_begin(st)),
                record
            );
            super::modify_rating(st, 5);
            assert_eq!(super::fixture::rating(st), 6);
            super::loading_vehicles_clear(st);
            VehicleRecord::delete(record);
        }
    }

    /// `GoodsEntry::ConvertState` of every status byte: `EverAccepted`, `LastMonth`,
    /// `CurrentMonth` and `AcceptedBigtick` become bits 0 to 3, and no other bit counts.
    #[test]
    fn a_goods_state_converts_its_four_acceptance_bits() {
        use crate::station_base::goods_entry::{States, convert_state};
        for status in 0..=u8::MAX {
            let expected = (0..4)
                .filter(|bit| status & (4 << bit) != 0)
                .map(|bit| 1 << bit)
                .sum::<u8>();
            assert_eq!(convert_state(States::from_base(status)), expected);
        }
    }

    /// A new station and its goods entries start with the original's member defaults.
    #[test]
    fn a_new_station_has_the_original_defaults() {
        let station = BaseStation::default();
        let members = &station.members;
        assert_eq!(
            [
                members.time_since_load,
                members.time_since_unload,
                members.last_vehicle_type
            ],
            [255; 3]
        );
        assert_eq!(members.always_accepted.base(), 0);
        assert_eq!(members.delete_ctr, 0);
        let goods = &members.goods[63];
        assert_eq!(
            (goods.rating, goods.time_since_pickup, goods.last_age),
            (175, 255, 255)
        );
    }

    /// `Station::loading_vehicles` is a `std::list`: it keeps the order and the repeats of its
    /// vehicles, erasing one entry returns the next, and removing a vehicle takes every entry of
    /// it and leaves the others' nodes where they are.
    #[test]
    fn the_loading_queue_keeps_repeated_vehicles_in_order() {
        use super::{
            loading_vehicles_begin, loading_vehicles_erase, loading_vehicles_next,
            loading_vehicles_remove, loading_vehicles_value,
        };
        let st = &raw mut *Box::leak(Box::<BaseStation>::default());
        let [first, second]: [*mut VehicleRecord; 2] =
            [8, 16].map(std::ptr::without_provenance_mut);
        for vehicle in std::iter::repeat_n(first, 128).chain([second, first]) {
            super::fixture::queue(st, vehicle);
        }
        // SAFETY: The live station's queue, whose entries only carry the vehicles' addresses.
        unsafe {
            assert_eq!(loading_vehicles_size(st), 130);
            let begin = loading_vehicles_begin(st);
            let after = loading_vehicles_next(begin);
            let mut entry = loading_vehicles_erase(st, begin);
            assert_eq!((entry, loading_vehicles_begin(st)), (after, after));
            for _ in 0..127 {
                assert_eq!(loading_vehicles_value(entry), first);
                entry = loading_vehicles_next(entry);
            }
            assert_eq!(loading_vehicles_value(entry), second);
            assert_eq!(loading_vehicles_value(loading_vehicles_next(entry)), first);

            loading_vehicles_remove(st, first);
            assert_eq!(loading_vehicles_begin(st), entry);
            assert_eq!(
                (loading_vehicles_size(st), loading_vehicles_value(entry)),
                (1, second)
            );
            assert!(loading_vehicles_next(entry).is_null());
            assert!(loading_vehicles_erase(st, entry).is_null());
            assert_eq!(loading_vehicles_size(st), 0);
        }
    }

    /// `UpdateStationRating` with a rating callback: variable 0x18 packs the time since the last
    /// pickup, the largest waiting amount and the last speed, and 0x10 names the last vehicle
    /// type. A result replaces the speed, time and waiting parts, as a signed 15 bit number; a
    /// failed one leaves them. The rating moves two steps towards it. No random number is drawn:
    /// the table's draw ends the test. The values are the reference game's, from the retired
    /// `cargo-rating` case of `tools/simulation/engines-console.cpp`.
    #[test]
    #[expect(unsafe_code, reason = "edits the test's station and runs its tick")]
    fn the_rating_callback_replaces_the_original_parts() {
        use crate::cargotype::CargoSpec;
        use crate::newgrf_callbacks::{CallbackID, CargoCallbackMask, CargoCallbackMasks};
        use crate::newgrf_spritegroup::fixture::sprite_groups;
        use crate::newgrf_spritegroup::test_groups::{callback, read, resolved, store};
        use crate::newgrf_spritegroup::{VarSpriteGroupScope, get_register};
        use crate::station_type::{StationFacilities, StationFacility};

        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
        // Binds the recording window table.
        crate::window_func::testing::take();
        let (station_pool, st) =
            crate::test_kit::TestStations::one(StationID::from_base(0), |st| {
                crate::base_station_base::add_facilities(
                    st,
                    StationFacilities::from_element(StationFacility::Train),
                );
            });
        let shared = crate::services::Services {
            company_identity: crate::test_kit::no_companies,
            station_pool,
            sprite_groups,
            ..crate::test_tables::SHARED
        };
        let w = super::World {
            shared: &raw const shared,
            ..crate::test_tables::STATION_WORLD
        };
        let mut registry =
            crate::cargo_registry::TestCargoRegistry::new().shared(&raw const shared);
        for (answer, rating) in [
            (255, 130),
            (0x4001, 126),
            (crate::newgrf_callbacks::CALLBACK_FAILED, 126),
        ] {
            let mut adjusts = [read(0x18, 0), store(0x100)].to_vec();
            adjusts.extend([read(0x10, 0), store(0x101)]);
            adjusts.extend([read(0x0C, 0), store(0x102)]);
            registry = registry.spec(
                0,
                CargoSpec {
                    bitnum: 0,
                    group: resolved(
                        VarSpriteGroupScope::VSG_SCOPE_SELF,
                        adjusts,
                        callback(answer),
                    ),
                    callback_mask: CargoCallbackMasks::from_element(
                        CargoCallbackMask::StationRatingCalc,
                    ),
                    ..CargoSpec::DEFAULT
                },
            );
            super::fixture::rate(st, 128);
            // SAFETY: The test's live station and tables; field-sized stores before the tick.
            unsafe {
                let members = &raw mut (*st).members;
                (*members).last_vehicle_type = VehicleType::VEH_ROAD.to_underlying();
                let ge = super::goods(st, CargoType::from_base(0));
                (*ge).time_since_pickup = 4;
                (*ge).last_speed = 100;
                (*ge).max_waiting_cargo = 321;
                crate::base_station_base::set_delete_ctr(st, 184);
                super::station_handle_small_tick(st, &w, &crate::test_tables::STATION_LINKS);
            }
            assert_eq!(super::fixture::rating(st), rating, "answer {answer:#x}");
            let callback = CallbackID::CBID_CARGO_STATION_RATING_CALC.to_underlying();
            assert_eq!(
                [0x100, 0x101, 0x102].map(get_register),
                [5 | 321 << 8 | 100 << 24, 0x11, i32::from(callback)]
            );
        }
        drop(registry);
    }
}
