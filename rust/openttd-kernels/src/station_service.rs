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
//! Each `Service` (allocated by `create` and released by `destroy`) owns station-level scalar
//! `Fields` (`always_accepted`, `delete_ctr`, `time_since_load`, `time_since_unload`,
//! `last_vehicle_type`), `cargo: [CargoFields; NUM_CARGO]` (`max_waiting_cargo`, `status`,
//! `time_since_pickup`, `rating`, `last_speed`, `last_age`, `amount_fract`),
//! `queue: Vec<*mut QueueEntry>` (individually heap-allocated linked-list nodes), and
//! `catchment: crate::station::Catchment`. External dependencies arrive through `World`, `Links`,
//! and `Loading`; `LoadingStation`, `LoadingContext`, `RefitContext`, and `VehicleCargo` operate
//! directly on `crate::cargo_storage` cargo lists.
//!
//! Entry points include the `extern "C"` exports (`openttd_rust_goods_convert_state`,
//! `openttd_rust_station_service_{new,destroy,fields,cargo}`,
//! `openttd_rust_station_queue_{size,push,remove,clear,first,next,value,erase_node}`,
//! `openttd_rust_station_acceptance`, and `openttd_rust_station_acceptance_mask`) plus internal
//! `acceptance_mask`, `update_station_acceptance`, `station_monthly_loop`,
//! `move_goods_to_station`, `reroute_cargo`, `on_tick_station`, `prepare_unload`,
//! `load_unload_station`, `load_station`, `modify_rating`, `clear_ratings`, `record_delivery`,
//! `always_accepts`, and `activity`. `LinkGraph` and `LinkGraphJob` storage is Rust-owned
//! (`RustPool`-backed `OpenTTDLiveGraph` in `crate::linkgraph::live` and
//! `OpenTTDLinkGraphJobRecord` behind C++ shells in `src/linkgraph/{linkgraph,linkgraphjob}.h`);
//! native C++ retains `BaseStation`/`Station` shells and pools, `GoodsEntry` data-container slots
//! reached via `Links`, payment objects, text effects, `LinkGraph`/`LinkGraphJob` C++ shells,
//! the native `OrderList` pool, and vehicle shells.
//!
//! `Service` addresses remain stable for the shell lifetime, including indexed loading and
//! retired-station reuse. Each `QueueEntry` stays raw-owned without `&mut` or `Box` reborrows
//! until erased or freed in `Drop for Service` after native aliases end, because native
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
use crate::base_station_base::xy;
use crate::bitmath_func::{clr_bit64, gb, has_bit, has_bit64, set_bit64};
use crate::cargo_payment::NativePayment;
use crate::cargo_storage::{StationCargoList, VehicleCargoList};
use crate::cargo_type::{CargoArray, CargoType, CargoTypes};
use crate::cargopacket::MoveToAction;
use crate::cargotype::{CargoClass, CargoClasses, is_cargo_in_class};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::linkgraph::live::{self, LinkGraph};
use crate::linkgraph_type::NodeID;
use crate::math::{ceil_div, clamp_to_u8, clamp_to_u16};
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlag, NewsReference, NewsStyle, NewsType};
use crate::order_type::{OrderListID, OrderLoadType, OrderType, OrderUnloadType};
use crate::orders::{NativeOrderList, OrderListRef};
use crate::services_assert::native_check;
use crate::station::{BaseStation, Station};
use crate::station_base::goods_entry::{
    self, State as GoodsState, States as GoodsStates, convert_state,
};
use crate::station_base::{
    INITIAL_STATION_RATING, MAX_STATION_RATING, has_vehicle_ever_tried_loading,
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
use crate::vehicle_base::{OpenTTDVehicleShell, VehState, VehStates};
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::VehicleType;
use crate::window_func::set_window_dirty;
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr::NonNull;
/// `GoodsEntry::ConvertState`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_goods_convert_state(status: u8) -> u8 {
    convert_state(GoodsStates::from_base(status))
}

/// The Rust-owned scalar fields of a `GoodsEntry`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CargoFields {
    /// Max cargo from this station waiting at any station.
    pub max_waiting_cargo: u32,
    /// Status of this cargo, see `GoodsEntry::State`.
    pub status: u8,
    /// Number of rating-intervals (up to 255) since the last vehicle tried to
    /// load this cargo. The unit used is `STATION_RATING_TICKS`. This does not
    /// imply there was any cargo to load.
    pub time_since_pickup: u8,
    /// Station rating for this cargo.
    pub rating: u8,
    /// Maximum speed (up to 255) of the last vehicle that tried to load this
    /// cargo. This does not imply there was any cargo to load. The unit used is
    /// a special vehicle-specific speed unit for station ratings.
    /// - Trains: km-ish/h
    /// - RV: km-ish/h
    /// - Ships: 0.5 * km-ish/h
    /// - Aircraft: 8 * mph
    pub last_speed: u8,
    /// Age in years (up to 255) of the last vehicle that tried to load this
    /// cargo. This does not imply there was any cargo to load.
    pub last_age: u8,
    /// Fractional part of the amount in the cargo list.
    pub amount_fract: u8,
}
impl Default for CargoFields {
    fn default() -> Self {
        Self {
            max_waiting_cargo: 0,
            status: 0,
            time_since_pickup: 255,
            rating: crate::station_base::INITIAL_STATION_RATING,
            last_speed: 0,
            last_age: 255,
            amount_fract: 0,
        }
    }
}
#[repr(C)]
pub struct Fields {
    /// Bitmask of always accepted cargo types (by houses, HQs, industry tiles when industry doesn't accept cargo)
    pub always_accepted: u64,
    pub delete_ctr: u8,
    pub time_since_load: u8,
    pub time_since_unload: u8,
    pub last_vehicle_type: u8,
}
pub struct Service {
    fields: Fields,
    cargo: [CargoFields; CargoType::NUM_CARGO.base() as usize],
    // Each entry is raw-owned: native iterators retain raw pointers, so even a
    // temporary Box/&mut reborrow on a surviving entry would invalidate them.
    queue: Vec<*mut QueueEntry>,
    catchment: crate::station::Catchment,
}
/// The station's catchment state, for immediate borrows only.
/// # Safety
/// `state` is a live owner.
pub(crate) unsafe fn catchment(state: *mut Service) -> *mut crate::station::Catchment {
    unsafe { &raw mut (*state).catchment }
}
/// `HasBit(st->always_accepted, cargo)`.
///
/// # Safety
/// Live serialized station owner; no callback occurs during these accesses.
pub(crate) unsafe fn always_accepts(state: *const Service, cargo: CargoType) -> bool {
    has_bit64(unsafe { (*state).fields.always_accepted }, cargo.base())
}
/// `DeliverGoods`'s `status.Set({EverAccepted, CurrentMonth, AcceptedBigtick})`.
///
/// # Safety
/// Live serialized station owner and valid cargo slot.
pub(crate) unsafe fn record_delivery(state: *mut Service, cargo: CargoType) {
    let ge = unsafe { cp(state, cargo) };
    let mut status = GoodsStates::from_base(unsafe { (*ge).status });
    status.set(GoodsState::EverAccepted);
    status.set(GoodsState::CurrentMonth);
    status.set(GoodsState::AcceptedBigtick);
    unsafe { (&raw mut (*ge).status).write(status.base()) };
}
/// Clear every goods rating at the failed-bribe point, without crossing back
/// into the native station shell.
/// # Safety
/// The caller supplies a live serialized station owner.
pub(crate) unsafe fn clear_ratings(state: *mut Service) {
    // SAFETY: No callback or other access while the immediate slots are written.
    for cargo in unsafe { &mut (*state).cargo } {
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
/// `state` is a live station owner whose fields are not being accessed concurrently.
pub(crate) unsafe fn activity(state: *const Service) -> StationActivity {
    // SAFETY: Immediate field-sized reads from the caller's live serialized owner.
    unsafe {
        StationActivity {
            time_since_load: (&raw const (*state).fields.time_since_load).read(),
            time_since_unload: (&raw const (*state).fields.time_since_unload).read(),
        }
    }
}
impl Service {
    /// The Rust-owned part of `Station::Station`, with the members' defaults.
    fn new() -> Self {
        Self {
            fields: Fields {
                always_accepted: 0,
                delete_ctr: 0,
                time_since_load: 255,
                time_since_unload: 255,
                last_vehicle_type: VehicleType::VEH_INVALID.to_underlying(),
            },
            cargo: [CargoFields::default(); CargoType::NUM_CARGO.base() as usize],
            queue: Vec::new(),
            catchment: crate::station::Catchment::default(),
        }
    }
}
/// Allocate the Rust-owned part of a new station.
pub(crate) fn create() -> *mut Service {
    Box::into_raw(Box::new(Service::new()))
}
/// Release the Rust-owned part of a destroyed station.
/// # Safety
/// `state` came from `create` and is not used afterwards.
pub(crate) unsafe fn destroy(state: *mut Service) {
    unsafe {
        drop(Box::from_raw(state));
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_service_new() -> *mut Service {
    create()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_service_destroy(state: *mut Service) {
    unsafe { destroy(state) };
}
/// The station's Rust-owned scalar fields, for immediate field-sized access only.
/// # Safety
/// `state` is a live owner.
pub(crate) unsafe fn fields(state: *mut Service) -> *mut Fields {
    unsafe { &raw mut (*state).fields }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_service_fields(state: *mut Service) -> *mut Fields {
    unsafe { fields(state) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_service_cargo(
    state: *mut Service,
    cargo: u8,
) -> *mut CargoFields {
    unsafe { cp(state, CargoType::from_base(cargo)) }
}
/// `st->goods[cargo]`'s Rust-owned fields, for immediate field-sized access only.
/// # Safety
/// `state` is a live owner and `cargo` is below `NUM_CARGO`.
pub(crate) unsafe fn goods(state: *mut Service, cargo: CargoType) -> *mut CargoFields {
    unsafe { cp(state, cargo) }
}
pub struct QueueEntry {
    vehicle: *mut OpenTTDVehicleShell,
    next: *mut QueueEntry,
}
impl Drop for Service {
    fn drop(&mut self) {
        for entry in self.queue.drain(..) {
            // SAFETY: The owner uniquely owns each live, individually allocated
            // entry. Native aliases have ended before shell/owner destruction.
            unsafe {
                drop(Box::from_raw(entry));
            }
        }
    }
}
unsafe fn queue_relink(state: *mut Service) {
    let mut next = std::ptr::null_mut();
    // Borrow only the private vector of handles, never a live exported node.
    for &entry in unsafe { &(*state).queue }.iter().rev() {
        unsafe {
            (&raw mut (*entry).next).write(next);
        }
        next = entry;
    }
}
/// `st->loading_vehicles.size()`.
///
/// # Safety
/// `state` is a live owner.
pub(crate) unsafe fn loading_vehicles_size(state: *const Service) -> usize {
    unsafe { (*state).queue.len() }
}
/// `st->loading_vehicles.push_back(vehicle)`.
///
/// # Safety
/// `state` is a live owner and no queue node is borrowed.
unsafe fn loading_vehicles_push_back(state: *mut Service, vehicle: *mut OpenTTDVehicleShell) {
    let entry = Box::into_raw(Box::new(QueueEntry {
        vehicle,
        next: std::ptr::null_mut(),
    }));
    unsafe {
        if let Some(&last) = (*state).queue.last() {
            (&raw mut (*last).next).write(entry);
        }
        (*state).queue.push(entry);
    }
}
/// `st->loading_vehicles.remove(vehicle)`.
///
/// # Safety
/// `state` is a live owner; no removed node is used afterwards.
pub(crate) unsafe fn loading_vehicles_remove(
    state: *mut Service,
    vehicle: *mut OpenTTDVehicleShell,
) {
    unsafe {
        (*state).queue.retain(|&entry| {
            if (&raw const (*entry).vehicle).read() == vehicle {
                drop(Box::from_raw(entry));
                false
            } else {
                true
            }
        });
        queue_relink(state);
    }
}
/// `st->loading_vehicles.clear()`.
///
/// # Safety
/// `state` is a live owner; no node is used afterwards.
pub(crate) unsafe fn loading_vehicles_clear(state: *mut Service) {
    for entry in unsafe { (*state).queue.drain(..) } {
        unsafe {
            drop(Box::from_raw(entry));
        }
    }
}
/// `st->loading_vehicles.begin()`; null at the end.
///
/// # Safety
/// `state` is a live owner.
pub(crate) unsafe fn loading_vehicles_begin(state: *const Service) -> *mut QueueEntry {
    unsafe {
        (*state)
            .queue
            .first()
            .copied()
            .unwrap_or(std::ptr::null_mut())
    }
}
/// `++it` over `st->loading_vehicles`; null at the end.
///
/// # Safety
/// `entry` is a live node.
pub(crate) unsafe fn loading_vehicles_next(entry: *const QueueEntry) -> *mut QueueEntry {
    unsafe { (&raw const (*entry).next).read() }
}
/// `*it` over `st->loading_vehicles`: the vehicle shell.
///
/// # Safety
/// `entry` is a live node.
pub(crate) unsafe fn loading_vehicles_value(entry: *const QueueEntry) -> *mut OpenTTDVehicleShell {
    unsafe { (&raw const (*entry).vehicle).read() }
}
/// `st->loading_vehicles.erase(it)`, returning the successor.
///
/// # Safety
/// `entry` is a live node of this owner.
unsafe fn loading_vehicles_erase(state: *mut Service, entry: *mut QueueEntry) -> *mut QueueEntry {
    let successor = unsafe { (&raw const (*entry).next).read() };
    let index = unsafe {
        (*state)
            .queue
            .iter()
            .position(|&node| node == entry)
            .unwrap_unchecked()
    };
    unsafe {
        let entry = (*state).queue.remove(index);
        drop(Box::from_raw(entry));
        queue_relink(state);
    }
    successor
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_size(state: *const Service) -> usize {
    unsafe { loading_vehicles_size(state) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_push(
    state: *mut Service,
    vehicle: *mut crate::vehicle_base::OpenTTDVehicleShell,
) {
    unsafe { loading_vehicles_push_back(state, vehicle) };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_remove(
    state: *mut Service,
    vehicle: *mut crate::vehicle_base::OpenTTDVehicleShell,
) {
    unsafe { loading_vehicles_remove(state, vehicle) };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_clear(state: *mut Service) {
    unsafe { loading_vehicles_clear(state) };
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_first(
    state: *const Service,
) -> *mut QueueEntry {
    unsafe { loading_vehicles_begin(state) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_next(
    _state: *const Service,
    entry: *const QueueEntry,
) -> *mut QueueEntry {
    unsafe { loading_vehicles_next(entry) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_value(
    entry: *const QueueEntry,
) -> *mut crate::vehicle_base::OpenTTDVehicleShell {
    unsafe { loading_vehicles_value(entry) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_queue_erase_node(
    state: *mut Service,
    entry: *mut QueueEntry,
) -> *mut QueueEntry {
    unsafe { loading_vehicles_erase(state, entry) }
}

#[repr(C)]
pub struct StationExclusivity {
    pub(crate) counter: u8,
    pub(crate) exclusive: u8,
}
#[repr(C)]
pub struct CargoCapacity {
    pub(crate) owner: *const crate::cargo_storage::VehicleCargoList,
    pub(crate) cargo: u8,
}
#[repr(C)]
pub struct LoadingControl {
    pub(crate) ticks: u16,
    pub(crate) unload_type: u8,
    pub(crate) load_type: u8,
    pub(crate) refit_cargo: u8,
    pub(crate) refit: bool,
    pub(crate) full_load: bool,
    pub(crate) stop: bool,
    pub(crate) gradual: bool,
    pub(crate) improved: bool,
}
#[repr(C)]
pub struct LoadingPart {
    pub(crate) cargo: u8,
    pub(crate) unloading: bool,
}
#[repr(C)]
pub struct LoadingWait {
    pub(crate) lateness: i32,
    pub(crate) wait: u16,
}
#[repr(C)]
pub struct World {
    /// `Station::From(st)`.
    pub(crate) as_station: extern "C" fn(*mut BaseStation) -> *mut crate::station::Station,
    pub(crate) graphs: &'static live::Services,
    pub(crate) station: extern "C" fn(u16) -> LoadingStation,
    pub(crate) station_owner: extern "C" fn(*mut BaseStation) -> u8,
    pub(crate) station_exclusivity: extern "C" fn(*mut BaseStation) -> StationExclusivity,
    pub(crate) get: extern "C" fn(u16) -> *mut BaseStation,
    pub(crate) owner: extern "C" fn(*mut BaseStation) -> *mut Service,
    pub(crate) pool_size: extern "C" fn() -> usize,
    pub(crate) environment: crate::services::EnvironmentServices,
    pub(crate) facilities: extern "C" fn(*mut BaseStation) -> u8,
    pub(crate) is_station: extern "C" fn(*mut BaseStation) -> bool,
    pub(crate) town_statue: extern "C" fn(*mut BaseStation) -> bool,
    pub(crate) packet_available: extern "C" fn() -> bool,
    pub(crate) rating_redraw: extern "C" fn(*mut BaseStation, bool),
    pub(crate) delete_station: extern "C" fn(*mut BaseStation),

    pub(crate) append_packet: extern "C" fn(*mut BaseStation, u8, u32, crate::source_type::Source),
    pub(crate) station_list_invalidation: extern "C" fn(*mut BaseStation, i32),

    /// `Station::MarkTilesDirty(cargo_change)`.
    pub(crate) mark_tiles: extern "C" fn(*mut BaseStation, bool),
    pub(crate) cargo_registry: *const crate::cargo_registry::Services,
    pub(crate) shared: *const crate::services::Services,
}
impl World {
    fn random(&self) -> u32 {
        // SAFETY: the immutable shared table outlives this synchronous entry.
        let shared = unsafe { &*self.shared };
        (shared.random)(shared.context)
    }
    /// `BaseStation::IsInUse`: any facility other than a waypoint.
    pub(crate) fn in_use(&self, st: *mut BaseStation) -> bool {
        crate::base_station_base::is_in_use(StationFacilities::from_base((self.facilities)(st)))
    }
    /// `st->owner == _local_company`.
    fn local_owner(&self, st: *mut BaseStation) -> bool {
        // SAFETY: The shared table is immutable for the process lifetime.
        let local = unsafe { ((*self.shared).local_company)() };
        (self.station_owner)(st) == local
    }
    /// `_settings_game.order.selectgoods`, from the settings catalog.
    fn select_goods(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
        unsafe { (*self.shared).settings().selectgoods.read() }
    }
}
// Field-sized operations avoid owner borrows while C++ aliases are live. A copied
// observation is used only up to the next original write/observation point.
/// `&st->goods[cargo]`.
unsafe fn cp(state: *mut Service, cargo: CargoType) -> *mut CargoFields {
    unsafe {
        (&raw mut (*state).cargo)
            .cast::<CargoFields>()
            .add(usize::from(cargo.base()))
    }
}
/// `ge->status = status`.
unsafe fn set_goods_status(ge: *mut CargoFields, status: GoodsStates) {
    unsafe { (&raw mut (*ge).status).write(status.base()) };
}
/// `GoodsEntry::HasRating()` of a live station owner.
pub(crate) fn has_rating(state: *mut Service, cargo: CargoType) -> bool {
    // SAFETY: scalar read of the live serialized owner; no borrow survives.
    unsafe { CargoFields::has_rating(cp(state, cargo)) }
}
/// The members and methods of a live `GoodsEntry` that the `NewGRF` station variables read,
/// each a field-sized load through the entry's pointer.
impl CargoFields {
    /// `GoodsEntry::status`.
    ///
    /// # Safety
    /// `ge` is a live goods entry.
    pub(crate) unsafe fn status(ge: *const Self) -> GoodsStates {
        GoodsStates::from_base(unsafe { (&raw const (*ge).status).read() })
    }
    /// `GoodsEntry::time_since_pickup`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn time_since_pickup(ge: *const Self) -> u8 {
        unsafe { (&raw const (*ge).time_since_pickup).read() }
    }
    /// `GoodsEntry::rating`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn rating(ge: *const Self) -> u8 {
        unsafe { (&raw const (*ge).rating).read() }
    }
    /// `GoodsEntry::last_speed`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn last_speed(ge: *const Self) -> u8 {
        unsafe { (&raw const (*ge).last_speed).read() }
    }
    /// `GoodsEntry::last_age`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn last_age(ge: *const Self) -> u8 {
        unsafe { (&raw const (*ge).last_age).read() }
    }
    /// `GoodsEntry::HasVehicleEverTriedLoading`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn has_vehicle_ever_tried_loading(ge: *const Self) -> bool {
        has_vehicle_ever_tried_loading(unsafe { Self::last_speed(ge) })
    }
    /// `GoodsEntry::HasRating`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn has_rating(ge: *const Self) -> bool {
        goods_entry::has_rating(unsafe { Self::status(ge) })
    }
    /// `GoodsEntry::ConvertState`.
    ///
    /// # Safety
    /// As [`Self::status`].
    pub(crate) unsafe fn convert_state(ge: *const Self) -> u8 {
        convert_state(unsafe { Self::status(ge) })
    }
}
/// `GetAcceptanceMask`: get a mask of the cargo types that the station accepts.
pub(crate) unsafe fn acceptance_mask(state: *mut Service) -> CargoTypes {
    let mut mask = 0;
    for cargo in 0..CargoType::NUM_CARGO.base() {
        if unsafe { CargoFields::status(cp(state, CargoType::from_base(cargo))) }
            .test(GoodsState::Acceptance)
        {
            set_bit64(&mut mask, cargo);
        }
    }
    CargoTypes::from_base(mask)
}
/// Native facade for the canonical `GetAcceptanceMask` reducer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_acceptance_mask(state: *mut Service) -> u64 {
    unsafe { acceptance_mask(state) }.base()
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
    let list = l.station_cargo(st, cargo);
    if list.is_null() {
        return;
    }
    let mut waiting_per_source = crate::cargo_storage::StationCargoAmountMap::new();
    // SAFETY: The goods entry's live list and the immutable storage table.
    unsafe {
        crate::cargo_storage::StationCargoList::truncate(
            list.cast_mut(),
            l.storage(),
            amount,
            Some(&mut waiting_per_source),
        );
    }
    for (&source, &waiting) in &waiting_per_source {
        let source_station = (w.get)(source.base());
        if source_station.is_null() {
            continue;
        }
        let source_ge = unsafe { cp((w.owner)(source_station), cargo) };
        unsafe {
            (&raw mut (*source_ge).max_waiting_cargo)
                .write((*source_ge).max_waiting_cargo.max(waiting));
        }
    }
}
/// Original `ShowRejectOrAcceptNews`: add news item for when a station changes which cargoes
/// it accepts. `cargoes` is the bit mask of cargo types to list; `reject` is true iff the
/// station rejects the cargo types.
fn show_reject_or_accept_news(st: *mut BaseStation, cargoes: CargoTypes, reject: bool, w: &World) {
    let msg = if reject {
        STR_NEWS_STATION_NO_LONGER_ACCEPTS_CARGO_LIST
    } else {
        STR_NEWS_STATION_NOW_ACCEPTS_CARGO_LIST
    };
    let index = crate::base_station_base::index(w.graphs, st);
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
/// `UpdateStationAcceptance`: update the acceptance for a station.
pub(crate) unsafe fn update_station_acceptance(st: *mut BaseStation, show_msg: bool, w: &World) {
    let state = (w.owner)(st);
    /* old accepted goods types */
    let old_acc = unsafe { acceptance_mask(state) };
    /* And retrieve the acceptance. */
    let mut acceptance = [0_u32; CargoType::NUM_CARGO.base() as usize];
    // SAFETY: Live owner; the tile procs cannot reset this station's catchment.
    if !unsafe { crate::station::rect_is_empty(state) } {
        let c = crate::station::Ctx::from_shared(unsafe { &*w.shared });
        let always: *mut CargoTypes = unsafe { &raw mut (*state).fields.always_accepted }.cast();
        acceptance = unsafe { crate::station::get_acceptance_around_station(state, always, &c) };
    }
    /* Adjust in case our station only accepts fewer kinds of goods */
    let facilities = StationFacilities::from_base((w.facilities)(st));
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
        let ge = unsafe { cp(state, cargo) };
        let mut status = unsafe { CargoFields::status(ge) };
        status.set_to(GoodsState::Acceptance, amt >= 8);
        unsafe { set_goods_status(ge, status) };
        unsafe {
            live::station_demand(st, cargo, amt / 8, w.graphs);
        }
    }
    /* Only show a message in case the acceptance was actually changed. */
    let new_acc = unsafe { acceptance_mask(state) };
    if old_acc == new_acc {
        return;
    }
    /* show a message to report that the acceptance was changed? */
    if show_msg && w.local_owner(st) && w.in_use(st) {
        /* Combine old and new masks to get changes */
        let accepts = CargoTypes::from_base(new_acc.base() & !old_acc.base());
        let rejects = CargoTypes::from_base(!new_acc.base() & old_acc.base());
        /* Show news message if there are any changes */
        if accepts.base() != 0 {
            show_reject_or_accept_news(st, accepts, false, w);
        }
        if rejects.base() != 0 {
            show_reject_or_accept_news(st, rejects, true, w);
        }
    }
    /* redraw the station view since acceptance changed */
    // `SetWindowWidgetDirty` of the ratings list; the same redraw as unchanged waiting.
    (w.rating_redraw)(st, false);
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
    let state = (w.owner)(st);
    /* Collect cargoes accepted since the last big tick. */
    let mut cargoes = CargoTypes::from_base(0);
    for cargo_type in 0..CargoType::NUM_CARGO.base() {
        let cargo_type = CargoType::from_base(cargo_type);
        if unsafe { CargoFields::status(cp(state, cargo_type)) }.test(GoodsState::AcceptedBigtick) {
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
        crate::station::for_each_catchment_tile(state, &c, |tile| {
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
    let state = (w.owner)(st);
    let mut waiting_changed = false;
    byte_inc_sat(unsafe { &raw mut (*state).fields.time_since_load });
    byte_inc_sat(unsafe { &raw mut (*state).fields.time_since_unload });
    for cs in crate::cargotype::iterate(unsafe { &*w.cargo_registry }) {
        let cargo = cs.index();
        let ge = unsafe { cp(state, cargo) };
        /* The station might not currently be moving this cargo. */
        if !goods_entry::has_rating(unsafe { CargoFields::status(ge) }) {
            /* Slowly increase the rating back to its original level in the case we
             *  didn't deliver cargo yet to this station. This happens when a bribe
             *  failed while you didn't moved that cargo yet to a station. */
            unsafe {
                if (*ge).rating < INITIAL_STATION_RATING {
                    (&raw mut (*ge).rating).write((*ge).rating + 1);
                }
            }
            /* Nothing else to do with this cargo. */
            continue;
        }
        byte_inc_sat(unsafe { &raw mut (*ge).time_since_pickup });
        /* If this cargo hasn't been picked up in a long time, get rid of it. */
        if unsafe { (*ge).time_since_pickup } == 255 && w.select_goods() {
            unsafe {
                let mut status = CargoFields::status(ge);
                status.reset(GoodsState::Rating);
                set_goods_status(ge, status);
                (&raw mut (*ge).last_speed).write(0);
                truncate_cargo(st, cargo, u32::MAX, w, l);
            }
            waiting_changed = true;
            continue;
        }
        let mut skip = false;
        let mut rating = 0_i32;
        // SAFETY: Null or the station's live list, read before any call.
        let list = unsafe { l.station_cargo(st, cargo).as_ref() };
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
            let last_vehicle_type =
                VehicleType::from_underlying(unsafe { (*state).fields.last_vehicle_type });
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
            let mut waittime = unsafe { (*ge).time_since_pickup };
            if VehicleType::from_underlying(unsafe { (*state).fields.last_vehicle_type })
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
        if (w.town_statue)(st) {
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
                unsafe { l.station_cargo(st, cargo).as_ref() }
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
    // `SetWindowDirty` of the whole window when waiting changed; otherwise only the ratings list.
    (w.rating_redraw)(st, waiting_changed);
}
/// The economy monthly loop for stations (`_economy_stations_monthly`).
pub(crate) unsafe fn station_monthly_loop(w: &World) {
    for id in 0..(w.pool_size)() {
        let st = (w.get)(id as u16);
        if st.is_null() || !(w.is_station)(st) {
            continue;
        }
        let state = (w.owner)(st);
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let ge = unsafe { cp(state, cargo) };
            let mut status = unsafe { CargoFields::status(ge) };
            status.set_to(GoodsState::LastMonth, status.test(GoodsState::CurrentMonth));
            status.reset(GoodsState::CurrentMonth);
            unsafe { set_goods_status(ge, status) };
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
    if !(w.packet_available)() {
        return 0;
    }
    let state = (w.owner)(st);
    let ge = unsafe { cp(state, cargo) };
    amount = amount.wrapping_add(u32::from(unsafe { (*ge).amount_fract }));
    unsafe {
        (&raw mut (*ge).amount_fract).write(gb(amount, 0, 8) as u8);
    }
    amount >>= 8;
    /* No new "real" cargo item yet. */
    if amount == 0 {
        return 0;
    }
    (w.append_packet)(st, cargo.base(), amount, source);
    unsafe {
        live::station_supply(st, cargo, amount, w.graphs, visits.schedule);
    }
    if !goods_entry::has_rating(unsafe { CargoFields::status(ge) }) {
        (w.station_list_invalidation)(st, 0);
        let mut status = unsafe { CargoFields::status(ge) };
        status.set(GoodsState::Rating);
        unsafe { set_goods_status(ge, status) };
    }
    let xy = crate::base_station_base::xy(st);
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
        (w.as_station)(st),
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
        WindowNumber::from(crate::base_station_base::index(w.graphs, st)),
    );
    (w.mark_tiles)(st, true);
    amount
}
/// `CanMoveGoodsToStation`, after the caller's observation of the station's owner and
/// service state.
fn can_move_goods_to_station(
    st: *mut BaseStation,
    state: *mut Service,
    owner: Owner,
    cargo: CargoType,
    w: &World,
) -> bool {
    /* Is the station reserved exclusively for somebody else? */
    if owner != Owner::OWNER_NONE {
        let observed = (w.station_exclusivity)(st);
        if observed.counter > 0 && CompanyID::from_base(observed.exclusive) != owner {
            return false;
        }
    }
    // SAFETY: scalar reads of the live serialized owner; no borrow survives.
    let ge = unsafe { cp(state, cargo) };
    /* Lowest possible rating, better not to give cargo anymore. */
    if unsafe { (*ge).rating } == 0 {
        return false;
    }
    /* Selectively servicing stations, and not this one. */
    if w.select_goods() && !has_vehicle_ever_tried_loading(unsafe { (*ge).last_speed }) {
        return false;
    }
    let facilities = StationFacilities::from_base((w.facilities)(st));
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
    let rating = |state| u32::from(unsafe { (*cp(state, cargo)).rating });
    let mut first_station = None;
    // The station, its service owner, its company and its share of the cargo.
    let mut used_stations: Vec<(*mut BaseStation, *mut Service, Owner, u32)> = Vec::new();
    // SAFETY: Caller contract; observations below do not change station sets.
    unsafe {
        crate::station::for_each_station(all_stations, |entry| {
            let st = entry.station;
            let owner = CompanyID::from_base((w.station_owner)(st));
            if exclusivity != Owner::INVALID_OWNER && exclusivity != owner {
                return;
            }
            let state = (w.owner)(st);
            if !can_move_goods_to_station(st, state, owner, cargo, w) {
                return;
            }
            /* Avoid allocating a vector if there is only one station to significantly
             * improve performance in this common case. */
            let Some(first) = first_station else {
                first_station = Some((st, state, owner, 0));
                return;
            };
            if used_stations.is_empty() {
                used_stations.reserve(2);
                used_stations.push(first);
            }
            used_stations.push((st, state, owner, 0));
        });
    };
    /* no stations around at all? */
    let Some((first_station, first_state, _, _)) = first_station else {
        return 0;
    };
    if used_stations.is_empty() {
        /* only one station around */
        amount = amount.wrapping_mul(rating(first_state) + 1);
        return unsafe { update_station_waiting(first_station, cargo, amount, source, w, visits) };
    }
    let mut company_best = [0_u32; Owner::OWNER_END.base() as usize]; // best rating for each company, including OWNER_NONE
    let mut company_sum = [0_u32; Owner::OWNER_END.base() as usize]; // sum of ratings for each company
    let mut best_rating = 0;
    let mut best_sum = 0_u32; // sum of best ratings for each company
    for &(_, state, owner, _) in &used_stations {
        let owner = usize::from(owner.base());
        let rating = rating(state);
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
    for (_, state, owner, share) in &mut used_stations {
        let owner = usize::from(owner.base());
        /* Multiply the amount by (company best / sum of best for each company) to get cargo allocated to a company
         * and by (station rating / sum of ratings in a company) to get the result for a single station. */
        *share = amount
            .wrapping_mul(company_best[owner])
            .wrapping_mul(rating(*state))
            / best_sum
            / company_sum[owner];
        moving = moving.wrapping_add(*share);
    }
    /* If there is some cargo left due to rounding issues distribute it among the best rated stations. */
    if amount > moving {
        used_stations.sort_by_key(|&(_, state, _, _)| std::cmp::Reverse(rating(state)));

        let map = crate::map_func::World::new(unsafe { &*w.shared });
        if map.types.assertions() {
            native_check!((amount - moving) as usize <= used_stations.len());
        }
        for i in 0..amount - moving {
            used_stations[i as usize].3 = used_stations[i as usize].3.wrapping_add(1);
        }
    }
    let mut moved = 0_u32;
    for (st, _, _, share) in used_stations {
        moved = moved
            .wrapping_add(unsafe { update_station_waiting(st, cargo, share, source, w, visits) });
    }
    moved
}

#[repr(C)]
pub struct Links {
    pub(crate) graphs: &'static live::Services,
    pub(crate) automatic_distribution: extern "C" fn(u8) -> bool,
    pub(crate) order_list: extern "C" fn(u16) -> *mut NativeOrderList,
    pub(crate) order_pool_size: extern "C" fn() -> usize,
    pub(crate) goods_entry:
        extern "C" fn(*mut BaseStation, u8) -> *const crate::station_base::GoodsEntry,
    /// `&st->goods[cargo].GetOrCreateData().cargo`.
    pub(crate) get_or_create_data_cargo:
        extern "C" fn(*mut Station, u8) -> *mut crate::cargo_storage::StationCargoList,
    pub(crate) station_resolver: *const crate::newgrf_station::Services,
    pub(crate) vehicle_resolver: *const crate::newgrf_vehicle::Services,
}
impl Links {
    pub(crate) fn storage(&self) -> &crate::cargo_storage::Services {
        unsafe { &*(*self.station_resolver).cargo }
    }
    pub(crate) fn station_cargo(
        &self,
        st: *mut BaseStation,
        cargo: CargoType,
    ) -> *const crate::cargo_storage::StationCargoList {
        unsafe { ((*self.station_resolver).cargo_owner)(st, cargo.base()) }
    }
    /// `GoodsEntry::AvailableCount`: the station list's available count, or zero where the
    /// goods entry has no data.
    pub(crate) fn available(&self, st: *mut BaseStation, cargo: CargoType) -> u32 {
        // SAFETY: Null or the station's live list.
        unsafe { self.station_cargo(st, cargo).as_ref() }
            .map_or(0, StationCargoList::available_count)
    }
}
/// `RerouteCargo`: reroute cargo of type `cargo` at station `st` or in any vehicles unloading
/// there. Make sure the cargo's new next hop is neither `avoid` nor `avoid2`.
pub(crate) unsafe fn reroute_cargo(
    st: *mut BaseStation,
    cargo: CargoType,
    avoid: StationID,
    avoid2: StationID,
    w: &World,
    l: &Links,
) {
    let storage = l.storage();
    let ge = (l.goods_entry)(st, cargo.base());
    /* Reroute cargo in station. */
    let list = l.station_cargo(st, cargo).cast_mut();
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
    let state = (w.owner)(st);
    let mut node = unsafe { loading_vehicles_begin(state) };
    if node.is_null() {
        return;
    }
    // SAFETY: The links table's process-wide vehicle table, present wherever a vehicle
    // is loading.
    let resolver = unsafe { &*l.vehicle_resolver };
    while !node.is_null() {
        let mut u = NonNull::new(unsafe { loading_vehicles_value(node) })
            .map(|shell| unsafe { VehicleRef::from_shell(shell.as_ptr(), resolver.vehicle) });
        while let Some(vehicle) = u {
            if vehicle.cargo_type(resolver) == cargo {
                unsafe {
                    let cargo = vehicle.cargo(resolver);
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
        let auto_distributed = (l.automatic_distribution)(cargo.base());
        let lg = live::station_graph(from, cargo, l.graphs);
        if lg.is_null() {
            continue;
        }
        let node = (l.graphs.node)(from, cargo.base());
        let mut to_remove = Vec::new();
        let count = unsafe { &*lg }.nodes[usize::from(node)].edges.len();
        for index in 0..count {
            let (destination, dest_node, last_update) = {
                let g = unsafe { &*lg };
                let e = &g.nodes[usize::from(node)].edges[index];
                (
                    g.nodes[usize::from(e.dest_node.base())].station,
                    e.dest_node,
                    e.last_update(),
                )
            };
            let to = (map.shared.base_station)(destination.base());
            let date = crate::timer_game_common::economy_date();
            if map.types.assertions() {
                native_check!((l.graphs.node)(to, cargo.base()) == dest_node.base());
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
                    let from_id = crate::base_station_base::index(l.graphs, from);
                    let to_id = crate::base_station_base::index(l.graphs, to);
                    // SAFETY: The links' vehicle resolver is installed for every entry that
                    // holds the links.
                    let orders = unsafe { &*l.vehicle_resolver }.vehicle.orders();
                    // `OrderList::Iterate()`: each ID below the pool's size, which is at most
                    // `End()`.
                    for id in (OrderListID::Begin.base()..OrderListID::End.base())
                        .take((l.order_pool_size)())
                        .map(OrderListID::from_base)
                    {
                        let shell = (l.order_list)(id.base());
                        if shell.is_null() {
                            continue;
                        }
                        let list = OrderListRef::of(shell, orders);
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
                        vehicles.push(unsafe {
                            list.get_first_shared_vehicle(orders).unwrap_unchecked()
                        });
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
                            || date - v.date_of_last_service(unsafe { &*l.vehicle_resolver })
                                <= LinkGraph::STALE_LINK_DEPOT_TIMEOUT
                        {
                            refresh_links(v, false, false, visits); // Don't allow merging. Otherwise lg might get deleted.
                        }
                        if unsafe { &*lg }.nodes[usize::from(node)].edges[index].last_update()
                            == date
                        {
                            crate::witness::hit(crate::witness::STATION_STALE_REFRESH);
                            updated = true;
                            break;
                        }
                        let next_shared = crate::orders::next_shared(v, orders);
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
                    to_remove.push((l.graphs.node)(to, cargo.base()));
                    let to_index = crate::base_station_base::index(l.graphs, to);
                    let ge = (l.goods_entry)(from, cargo.base());
                    let flows = (l.storage().flow_map)(ge.cast());
                    unsafe {
                        if !flows.is_null() {
                            (*flows).delete_flows(to_index);
                        }
                        reroute_cargo(
                            from,
                            cargo,
                            to_index,
                            crate::base_station_base::index(l.graphs, from),
                            w,
                            l,
                        );
                    }
                }
            } else {
                let unrestricted =
                    unsafe { &*lg }.nodes[usize::from(node)].edges[index].last_unrestricted_update;
                if unrestricted != EconomyTime::INVALID_DATE && date - unrestricted > timeout {
                    crate::witness::hit(crate::witness::STATION_STALE_RESTRICT);
                    unsafe { &mut *lg }.nodes[usize::from(node)].edges[index].restrict();
                    let to_index = crate::base_station_base::index(l.graphs, to);
                    let ge = (l.goods_entry)(from, cargo.base());
                    let flows = (l.storage().flow_map)(ge.cast());
                    unsafe {
                        if !flows.is_null() {
                            (*flows).restrict_flows(to_index);
                        }
                        reroute_cargo(
                            from,
                            cargo,
                            to_index,
                            crate::base_station_base::index(l.graphs, from),
                            w,
                            l,
                        );
                    }
                } else {
                    let restricted = unsafe { &*lg }.nodes[usize::from(node)].edges[index]
                        .last_restricted_update;
                    if restricted != EconomyTime::INVALID_DATE && date - restricted > timeout {
                        crate::witness::hit(crate::witness::STATION_STALE_RELEASE);
                        unsafe { &mut *lg }.nodes[usize::from(node)].edges[index].release();
                    }
                }
            }
        }
        /* Remove dead edges. */
        for r in to_remove {
            unsafe { &mut *lg }.nodes[usize::from(node)].remove_edge(NodeID::from_base(r));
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
    if StationFacilities::from_base((w.facilities)(st)).test(StationFacility::Waypoint)
        || !w.in_use(st)
    {
        return;
    }
    let state = (w.owner)(st);
    let mut b = unsafe { (*state).fields.delete_ctr }.wrapping_add(1);
    if i32::from(b) >= STATION_RATING_TICKS {
        b = 0;
    }
    unsafe {
        (&raw mut (*state).fields.delete_ctr).write(b);
    }
    if b == 0 {
        unsafe { update_station_rating(st, w, l) };
    }
}
/// `StationHandleBigTick`: called for each station once every 250 ticks. Not all stations
/// will get the tick at the same time. Returns true if the station is still valid (wasn't
/// deleted).
unsafe fn station_handle_big_tick(st: *mut BaseStation, w: &World) -> bool {
    let state = (w.owner)(st);
    if !w.in_use(st) {
        let delete_ctr = unsafe { (*state).fields.delete_ctr }.wrapping_add(1);
        unsafe {
            (&raw mut (*state).fields.delete_ctr).write(delete_ctr);
        }
        if delete_ctr >= 8 {
            (w.delete_station)(st);
        }
        return false;
    }
    if (w.is_station)(st) {
        unsafe { trigger_watched_cargo_callbacks(st, w) };
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let ge = unsafe { cp(state, cargo) };
            let mut status = unsafe { CargoFields::status(ge) };
            status.reset(GoodsState::AcceptedBigtick);
            unsafe { set_goods_status(ge, status) };
        }
    }
    if !StationFacilities::from_base((w.facilities)(st)).test(StationFacility::Waypoint) {
        unsafe { update_station_acceptance(st, true, w) };
    }
    true
}
/// `OnTick_Station`.
pub(crate) unsafe fn on_tick_station(w: &World, l: &Links, visits: &Visits) {
    if (w.environment.editor)() {
        return;
    }
    let mut id = 0_usize;
    while id < (w.pool_size)() {
        let st = (w.get)(id as u16);
        if !st.is_null() {
            unsafe { station_handle_small_tick(st, w, l) };
            // SAFETY: the immutable shared table outlives this synchronous entry.
            let counter = (unsafe { &*w.shared }.tick_counter)().wrapping_add(id as u64);
            /* Clean up the link graph about once a week. */
            if (w.is_station)(st) && counter % STATION_LINKGRAPH_TICKS as u64 == 0 {
                unsafe { delete_stale_links(st, w, l, visits) };
            }
            /* Spread out big-tick over STATION_ACCEPTANCE_TICKS ticks. */
            /* Stop processing this station if it was deleted */
            if counter % STATION_ACCEPTANCE_TICKS as u64 == 0
                && !unsafe { station_handle_big_tick(st, w) }
            {
                id += 1;
                continue;
            }
            /* Spread out station animation over STATION_ACCEPTANCE_TICKS ticks. */
            if counter % STATION_ACCEPTANCE_TICKS as u64 == 0 {
                let xy = crate::base_station_base::xy(st);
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
                if (w.is_station)(st) {
                    crate::newgrf_airport::trigger_airport_animation(
                        (w.as_station)(st),
                        AirportAnimationTrigger::AcceptanceTick,
                        CargoType::INVALID_CARGO,
                    );
                }
            }
        }
        id += 1;
    }
}

#[repr(C)]
pub struct Loading {
    /// The canonical cargo-list services for in-place vehicle list operations.
    pub(crate) cargo: *const crate::cargo_storage::Services,
    pub(crate) cargo_capacity: extern "C" fn(VehicleRef) -> CargoCapacity,
    pub(crate) control: extern "C" fn(VehicleRef) -> LoadingControl,
    pub(crate) create_payment: extern "C" fn(VehicleRef) -> *mut NativePayment,
    pub(crate) delete_payment: extern "C" fn(*mut NativePayment),
    /// `&front->fill_percent_te_id`, for immediate access only.
    pub(crate) fill_percent_te_id: extern "C" fn(VehicleRef) -> *mut crate::texteff::TextEffectID,
    pub(crate) get_payment: extern "C" fn(VehicleRef) -> *mut NativePayment,
    pub(crate) part: extern "C" fn(VehicleRef) -> LoadingPart,
    pub(crate) set_cargo_unloading: extern "C" fn(VehicleRef, bool),
    pub(crate) set_load_ticks: extern "C" fn(VehicleRef, u16),
    pub(crate) set_loading_finished: extern "C" fn(VehicleRef, bool),
    pub(crate) set_stop: extern "C" fn(VehicleRef, bool),
    /// `ShowFillingPercent(x, y, z, percent, colour)`.
    pub(crate) show_filling_percent:
        extern "C" fn(i32, i32, i32, u8, u32) -> crate::texteff::TextEffectID,
    pub(crate) station_length_penalty: extern "C" fn() -> bool,
    pub(crate) unload_type: extern "C" fn(VehicleRef) -> u8,
    /// `UpdateFillingPercent(te_id, percent, colour)`.
    pub(crate) update_filling_percent: extern "C" fn(crate::texteff::TextEffectID, u8, u32),
    pub(crate) vehicle: *const crate::vehicle::VehicleServices,
    pub(crate) wait_observation: extern "C" fn(VehicleRef) -> LoadingWait,
}

/// `v->cargo`: the vehicle's Rust-owned cargo list, resolved once per vehicle entry. Its
/// counts and reassignments run here on the owner the native cargo observation names, not
/// through native wrappers. The owner is stable for the vehicle's lifetime.
#[derive(Clone, Copy)]
struct VehicleCargo(*mut crate::cargo_storage::VehicleCargoList);
impl Loading {
    /// `v->cargo`.
    fn cargo_list(&self, v: VehicleRef) -> VehicleCargo {
        VehicleCargo((self.cargo_capacity)(v).owner.cast_mut())
    }
    /// The cargo-list services for in-place list operations.
    fn storage(&self) -> &crate::cargo_storage::Services {
        // SAFETY: The table names the immutable process-lifetime storage table.
        unsafe { &*self.cargo }
    }
}
impl VehicleCargo {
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
fn get_next_stopping_station(front: VehicleRef, l: &Loading) -> Vec<StationID> {
    let mut next_station = Vec::new();
    // SAFETY: The static base services outlive this synchronous call.
    let vehicle = unsafe { &*l.vehicle };
    crate::orders::get_next_stopping_station(
        front,
        &mut |station| {
            next_station.push(station);
        },
        vehicle.orders(),
    );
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
/// Native identities retained for one loading entry; no field borrow crosses a callback.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LoadingStation {
    pub(crate) native: *mut Station,
    pub(crate) base: *mut BaseStation,
    pub(crate) state: *mut Service,
}
/// `MayLoadUnderExclusiveRights`: test whether a vehicle can load cargo at a station even if
/// exclusive transport rights are present.
fn may_load_under_exclusive_rights(st: LoadingStation, v: VehicleRef, w: &World) -> bool {
    if CompanyID::from_base((w.station_owner)(st.base)) != Owner::OWNER_NONE {
        return true;
    }
    let observed = (w.station_exclusivity)(st.base);
    observed.counter == 0 || CompanyID::from_base(observed.exclusive) == v.owner()
}
/// `ReserveConsist`: reserves cargo if the full load order and `improved_load` is set or if
/// the current order allows autorefit.
fn reserve_consist(
    st: LoadingStation,
    u: VehicleRef,
    control: &LoadingControl,
    mut consist_capleft: Option<&mut CargoArray>,
    next_station: &[StationID],
    c: &LoadingContext<'_>,
) {
    let (w, l) = (c.w, c.l);
    /* If there is a cargo payment not all vehicles of the consist have tried to do the refit.
     * In that case, only reserve if it's a fixed refit and the equivalent of "articulated chain"
     * a vehicle belongs to already has the right cargo. */
    let must_reserve = !control.refit || (l.get_payment)(u).is_null();
    // SAFETY: The loading entry's links table holds the process-wide vehicle table.
    let grf = unsafe { &*c.visits.links.vehicle_resolver };
    let map = crate::map_func::World::new(unsafe { &*w.shared });
    let mut current = Some(u);
    while let Some(v) = current {
        if map.types.assertions() {
            native_check!(u32::from(v.cargo_cap()) >= l.cargo_list(v).remaining_count());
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
                && (must_reserve || CargoType::from_base(control.refit_cargo) == v.cargo_type(grf))
        };
        if reserve {
            // `ReserveCargoAction`.
            iterate_vehicle_parts(v, |part| {
                let cap = u32::from(part.cargo_cap());
                let cargo = l.cargo_list(part);
                let remaining = cargo.remaining_count();
                if cap > remaining && may_load_under_exclusive_rights(st, part, w) {
                    c.reserve(st, part, cargo, cap - remaining, next_station, grf);
                }
                true
            });
        }
        if let Some(ref mut consist_capleft) = consist_capleft
            && v.cargo_cap() != 0
        {
            let observed = (l.cargo_capacity)(v);
            let remaining = VehicleCargo(observed.owner.cast_mut()).remaining_count();
            let cargo = usize::from(observed.cargo);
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
    gradual_loading: bool,
    l: &Loading,
    vehicle_grf: &crate::newgrf_vehicle::Services,
    shared: &crate::services::Services,
) -> u32 {
    // SAFETY: the static base services outlive this synchronous call.
    let vehicle = unsafe { &*l.vehicle };
    let e = (vehicle.engine)(v);
    let mut load_amount = u32::from(e.info().load_amount());
    /* The default loadamount for mail is 1/4 of the load amount for passengers */
    let air_mail = v.r#type() == VehicleType::VEH_AIRCRAFT
        && !crate::aircraft::is_normal_aircraft(v.subtype());
    if air_mail {
        load_amount = ceil_div(load_amount, 4);
    }
    if gradual_loading {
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
        let multiplier = crate::cargotype::cargo_spec_get(
            crate::cargo_registry::services(),
            v.cargo_type(vehicle_grf),
        )
        .multiplier();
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
        let veh_id = v.index(base.groups.vehicles.newgrf());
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
    /// `&st->goods[cargo].GetOrCreateData().cargo`.
    fn station_cargo(&self, st: LoadingStation, cargo: CargoType) -> *mut StationCargoList {
        (self.visits.links.get_or_create_data_cargo)(st.native, cargo.base())
    }
    /// `st->goods[v->cargo_type].GetOrCreateData().cargo.Reserve(max_move, &v->cargo,
    /// next_station, v->GetCargoTile())`.
    fn reserve(
        &self,
        st: LoadingStation,
        v: VehicleRef,
        cargo: VehicleCargo,
        max_move: u32,
        next_station: &[StationID],
        vehicles: &crate::newgrf_vehicle::Services,
    ) {
        let list = self.station_cargo(st, v.cargo_type(vehicles));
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
    st: LoadingStation,
    next_station: &[StationID],
    mut new_cargo_type: CargoType,
    c: &LoadingContext<'_>,
) {
    let (w, l) = (c.w, c.l);
    let v_start = v.first_engine_part();
    // `IsEmptyAction`: the vehicle is either empty or has only reserved cargo.
    if !iterate_vehicle_parts(v_start, |part| l.cargo_list(part).stored_count() == 0) {
        return;
    }
    // SAFETY: The immutable shared and refit tables outlive this entry.
    let (shared, finance) =
        unsafe { (&*w.shared, (*c.refit.services).common.base.commands.finance) };
    let cur_company = (shared.current_company)();
    (finance.set_current_company)(v.owner().base());
    let mut refit_mask = (unsafe { &*l.vehicle }.engine)(v).info().refit_mask();
    // SAFETY: The loading entry's links table holds the process-wide vehicle table.
    let grf = unsafe { &*c.visits.links.vehicle_resolver };
    /* Remove old capacity from consist capacity and collect refit mask. */
    // `PrepareRefitAction`.
    iterate_vehicle_parts(v_start, |part| {
        let observed = (l.cargo_capacity)(part);
        let reserved = VehicleCargo(observed.owner.cast_mut()).reserved_count();
        let cargo = usize::from(observed.cargo);
        consist_capleft[cargo] =
            consist_capleft[cargo].wrapping_sub(u32::from(part.cargo_cap()).wrapping_sub(reserved));
        refit_mask |= (unsafe { &*l.vehicle }.engine)(part).info().refit_mask();
        true
    });
    let is_auto_refit = new_cargo_type == CargoType::CARGO_AUTO_REFIT;
    if is_auto_refit {
        /* Get a refittable cargo type with waiting cargo for next_station or StationID::Invalid(). */
        new_cargo_type = v_start.cargo_type(grf);
        for cargo_type in crate::cargotype::SetCargoBitIterator::new(refit_mask) {
            let list = c.visits.links.station_cargo(st.base, cargo_type);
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
                        && c.visits.links.available(st.base, cargo_type)
                            > c.visits.links.available(st.base, new_cargo_type)))
            {
                new_cargo_type = cargo_type;
            }
        }
    }
    /* Refit if given a valid cargo. */
    if new_cargo_type < CargoType::NUM_CARGO && new_cargo_type != v_start.cargo_type(grf) {
        /* StationID::Invalid() because in the DT_MANUAL case that's correct and in the DT_(A)SYMMETRIC
         * cases the next hop of the vehicle doesn't really tell us anything if the cargo had been
         * "via any station" before reserving. We rather produce some more "any station" cargo than
         * misrouting it. */
        // `ReturnCargoAction`.
        iterate_vehicle_parts(v_start, |part| {
            let list = c.station_cargo(st, part.cargo_type(grf));
            // SAFETY: The vehicle's and the station's live lists and the immutable storage
            // table.
            unsafe {
                VehicleCargoList::return_(
                    l.cargo_list(part).0,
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
            // SAFETY: The loading table's vehicle table is immutable and outlives the entry.
            let vehicles = unsafe { &*l.vehicle };
            let first = v.first();
            first.set_profit_this_year(
                vehicles,
                first
                    .profit_this_year(vehicles)
                    .saturating_sub(cost.wrapping_shl(8)),
            );
        }
    }
    /* Add new capacity to consist capacity and reserve cargo */
    // `FinalizeRefitAction`.
    let do_reserve = is_auto_refit || v.first().current_order().is_full_load();
    iterate_vehicle_parts(v_start, |part| {
        let part_cargo = l.cargo_list(part);
        if do_reserve {
            let remaining = part_cargo.remaining_count();
            c.reserve(
                st,
                part,
                part_cargo,
                u32::from(part.cargo_cap()).wrapping_sub(remaining),
                next_station,
                grf,
            );
        }
        let remaining = part_cargo.remaining_count();
        let cargo = usize::from(part.cargo_type(grf).base());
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
    let te_id = (l.fill_percent_te_id)(front);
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
pub(crate) fn prepare_unload(front_v: VehicleRef, w: &World, l: &Loading, links: &Links) {
    let curr_station = (w.station)(front_v.last_station_visited().base());
    unsafe {
        loading_vehicles_push_back(curr_station.state, front_v.shell());
    }
    /* At this moment loading cannot be finished */
    (l.set_loading_finished)(front_v, false);
    /* Start unloading at the first possible moment */
    (l.set_load_ticks)(front_v, 1);
    /* One CargoPayment per vehicle and the vehicle limit equals the
     * limit in number of CargoPayments. Can't go wrong. */
    let payment = (l.create_payment)(front_v);
    let next_station = get_next_stopping_station(front_v, l);
    if !has_orders(front_v)
        || OrderUnloadType::from_underlying((l.unload_type)(front_v)) != OrderUnloadType::NoUnload
    {
        let mut current = Some(front_v);
        while let Some(v) = current {
            let observed = (l.cargo_capacity)(v);
            let cargo_type = CargoType::from_base(observed.cargo);
            let ge = (links.goods_entry)(curr_station.base, cargo_type.base());
            let cargo = VehicleCargo(observed.owner.cast_mut());
            if u32::from(v.cargo_cap()) > 0 && cargo.total_count() > 0 {
                // SAFETY: The station's live Rust-owned goods fields, the vehicle's live list
                // and the payment created above.
                unsafe {
                    VehicleCargoList::stage(
                        cargo.0,
                        l.storage(),
                        &crate::cargo_storage::StageArgs {
                            accepted: CargoFields::status(cp(curr_station.state, cargo_type))
                                .test(GoodsState::Acceptance),
                            current_station: front_v.last_station_visited(),
                            next_station: &next_station,
                            unload_type: OrderUnloadType::from_underlying((l.unload_type)(front_v)),
                            ge,
                            cargo: cargo_type,
                            payment,
                            current_tile: v.get_cargo_tile(),
                        },
                    );
                }
                if cargo.unload_count() > 0 {
                    (l.set_cargo_unloading)(v, true);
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
    st: LoadingStation,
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
        let length = crate::station::get_platform_length(&world, st.base, tile);
        let overhang = cached_length.wrapping_sub(length.wrapping_mul(TILE_SIZE)) as i32;
        if overhang > 0 {
            ticks = ticks.wrapping_shl(1);
            ticks = ticks.wrapping_add(overhang.wrapping_mul(ticks) / 8);
        }
    }
    /* Always wait at least 1, otherwise we'll wait 'infinitively' long. */
    (l.set_load_ticks)(front, ticks.max(1) as u16);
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
    let st = (w.station)(front.last_station_visited().base());
    let next_station = get_next_stopping_station(front, l);
    let next_station = next_station.as_slice();
    let control = (l.control)(front);
    let use_autorefit =
        control.refit && CargoType::from_base(control.refit_cargo) == CargoType::CARGO_AUTO_REFIT;
    let mut consist_capleft: CargoArray = [0; CargoType::NUM_CARGO.base() as usize];
    if if control.improved && use_autorefit {
        (l.get_payment)(front).is_null()
    } else {
        control.full_load
    } {
        if control.full_load {
            crate::witness::hit(crate::witness::STATION_FULL_LOAD_RESERVE);
        }
        reserve_consist(
            st,
            front,
            &control,
            (use_autorefit && control.ticks != 0).then_some(&mut consist_capleft),
            next_station,
            c,
        );
    }
    /* We have not waited enough time till the next round of loading/unloading */
    if control.ticks != 0 {
        return;
    }
    if front.r#type() == VehicleType::VEH_TRAIN && {
        let tile = front.tile();
        let world = crate::map_func::World::new(unsafe { &*w.shared });
        !world.is_tile_type(tile, crate::tile_type::TileType::MP_STATION)
            || world.get_station_index(tile) != crate::base_station_base::index(w.graphs, st.base)
    } {
        /* The train reversed in the station. Take the "easy" way
         * out and let the train just leave as it always did. */
        (l.set_loading_finished)(front, true);
        (l.set_load_ticks)(front, 1);
        return;
    }
    let state = st.state;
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
    let payment = (l.get_payment)(front);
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
        let part = (l.part)(v);
        artic_part = artic_part.wrapping_add(1);
        let v_cargo = l.cargo_list(v);
        let mut cargo = CargoType::from_base(part.cargo);
        let mut ge = unsafe { cp(state, cargo) };
        if part.unloading
            && OrderUnloadType::from_underlying(control.unload_type) != OrderUnloadType::NoUnload
        {
            let cargo_count = v_cargo.unload_count();
            let mut amount_unloaded = if control.gradual {
                if cargo_count > 0 {
                    crate::witness::hit(crate::witness::STATION_GRADUAL_UNLOAD);
                }
                cargo_count.min(get_load_amount(
                    v,
                    control.gradual,
                    l,
                    vehicle_grf,
                    unsafe { &*w.shared },
                ))
            } else {
                cargo_count
            };
            if !unsafe { CargoFields::status(ge) }.test(GoodsState::Acceptance)
                && v_cargo.action_count(MoveToAction::MTA_DELIVER) > 0
            {
                crate::witness::hit(crate::witness::STATION_REJECTED_DELIVERY);
                /* The station does not accept our goods anymore. */
                let unload_type = OrderUnloadType::from_underlying(control.unload_type);
                if unload_type == OrderUnloadType::Transfer
                    || unload_type == OrderUnloadType::Unload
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
                        let list = c.station_cargo(st, cargo);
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
                if !goods_entry::has_rating(unsafe { CargoFields::status(ge) }) {
                    /* Upon transferring cargo, make sure the station has a rating. Fake a pickup for the
                     * first unload to prevent the cargo from quickly decaying after the initial drop. */
                    unsafe {
                        (&raw mut (*ge).time_since_pickup).write(0);
                        let mut status = CargoFields::status(ge);
                        status.set(GoodsState::Rating);
                        set_goods_status(ge, status);
                    }
                }
            }
            crate::witness::hit(crate::witness::STATION_UNLOAD_CARGO);
            if map.types.assertions() {
                native_check!(!payment.is_null());
            }
            let list = c.station_cargo(st, cargo);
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
                unsafe {
                    (&raw mut (*state).fields.time_since_unload).write(0);
                }
            }
            if control.gradual && remaining {
                completely_emptied = false;
            } else {
                /* We have finished unloading (cargo count == 0) */
                (l.set_cargo_unloading)(v, false);
            }
            current = v.next();
            continue;
        }
        /* Do not pick up goods when we have no-load set or loading is stopped. */
        if OrderLoadType::from_underlying(control.load_type) == OrderLoadType::NoLoad
            || control.stop
        {
            current = v.next();
            continue;
        }
        /* This order has a refit, if this is the first vehicle part carrying cargo and the whole vehicle is empty, try refitting. */
        if control.refit && artic_part == 1 {
            handle_station_refit(
                v,
                &mut consist_capleft,
                st,
                next_station,
                CargoType::from_base(control.refit_cargo),
                c,
            );
            cargo = v.cargo_type(vehicle_grf);
            ge = unsafe { cp(state, cargo) };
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
        let resolver = vehicle.newgrf();
        let age = (crate::timer_game_common::calendar_year() - front.build_year(resolver)).base();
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
                || c.visits.links.available(st.base, cargo) > 0)
                && may_load_under_exclusive_rights(st, v, w)
            {
                if v_cargo.stored_count() == 0 {
                    crate::newgrf_vehicle::trigger_vehicle_randomisation(
                        vehicle.newgrf(),
                        v,
                        crate::vehicle_type::VehicleRandomTrigger::NewCargo,
                    );
                }
                if control.gradual {
                    cap_left = cap_left.min(get_load_amount(
                        v,
                        control.gradual,
                        l,
                        vehicle_grf,
                        unsafe { &*w.shared },
                    ));
                }
                let list = c.station_cargo(st, cargo);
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
                    unsafe {
                        (&raw mut (*state).fields.time_since_load).write(0);
                        (&raw mut (*state).fields.last_vehicle_type)
                            .write(v.r#type().to_underlying());
                    }
                    // SAFETY: The list the load used, which is live; the read ends at once.
                    if unsafe { (*list).total_count() } == 0 {
                        let xy = crate::base_station_base::xy(st.base);
                        crate::newgrf_station::trigger_station_randomisation(
                            st.base,
                            xy,
                            StationRandomTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_station::trigger_station_animation(
                            st.base,
                            xy,
                            StationAnimationTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_airport::trigger_airport_animation(
                            st.native,
                            AirportAnimationTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_roadstop::trigger_road_stop_randomisation(
                            st.base,
                            xy,
                            StationRandomTrigger::CargoTaken,
                            cargo,
                        );
                        crate::newgrf_roadstop::trigger_road_stop_animation(
                            st.base,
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
                st.base,
                front.tile(),
                StationRandomTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
            crate::newgrf_station::trigger_station_animation(
                st.base,
                front.tile(),
                StationAnimationTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
        } else if front.r#type() == VehicleType::VEH_ROAD {
            crate::newgrf_roadstop::trigger_road_stop_randomisation(
                st.base,
                front.tile(),
                StationRandomTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
            crate::newgrf_roadstop::trigger_road_stop_animation(
                st.base,
                front.tile(),
                StationAnimationTrigger::VehicleLoads,
                CargoType::INVALID_CARGO,
            );
        }
    }
    /* Only set completely_emptied, if we just unloaded all remaining cargo */
    completely_emptied &= anything_unloaded;
    if !anything_unloaded {
        (l.delete_payment)(payment);
    }
    (l.set_stop)(front, false);
    if anything_loaded || anything_unloaded {
        if control.gradual {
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
            && !control.full_load
            && {
                let observed = (l.wait_observation)(front);
                front.current_order_time()
                    >= i32::from(observed.wait)
                        .wrapping_sub(observed.lateness)
                        .max(0)
            }
        {
            (l.set_stop)(front, true);
        }
        update_load_unload_ticks(front, st, new_load_unload_ticks, w, l);
    } else {
        update_load_unload_ticks(front, st, 20, w, l); // We need the ticks for link refreshing.
        let mut finished_loading = true;
        if control.full_load {
            if OrderLoadType::from_underlying(control.load_type) == OrderLoadType::FullLoadAny {
                /* if the aircraft carries passengers and is NOT full, then
                 * continue loading, no matter how much mail is in */
                if (front.r#type() == VehicleType::VEH_AIRCRAFT
                    && is_cargo_in_class(
                        front.cargo_type(vehicle_grf),
                        CargoClasses::from_element(CargoClass::Passengers),
                    )
                    && u32::from(front.cargo_cap()) > l.cargo_list(front).stored_count())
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
        (l.set_loading_finished)(front, finished_loading);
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
        let index = front.index(vehicles.newgrf());
        set_window_dirty(WindowClass::WC_VEHICLE_DETAILS, WindowNumber::from(index));
        (unsafe { &*vehicles.maintenance }.mark_dirty)(front);
    }
    if dirty_station {
        (w.mark_tiles)(st.base, true);
        set_window_dirty(
            WindowClass::WC_STATION_VIEW,
            WindowNumber::from(crate::base_station_base::index(w.graphs, st.base)),
        );
        set_window_dirty(
            WindowClass::WC_STATION_LIST,
            WindowNumber::from(CompanyID::from_base((w.station_owner)(st.base))),
        );
    }
}
/// `LoadUnloadStation`: load/unload the vehicles in this station according to the order
/// they entered.
// The empty-queue check stays inlined at the scheduler, before loading-table setup.
#[inline]
pub(crate) unsafe fn load_unload_station(
    state: *mut Service,
    world: *const World,
    loading: *const Loading,
    visits: *const Visits,
    out: *mut crate::services::CommandCost,
    temporary: *mut crate::services::CommandCost,
) {
    /* No vehicle is here... */
    // C++ supplies the queue owner directly: no callback precedes the empty
    // queue check, and the queue station is not the vehicles' loading station.
    let node = unsafe { loading_vehicles_begin(state) };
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
    unsafe { load_unload_station_queue(state, node, &c) };
}
/// Temporary adapter for `vehicle/scheduler.rs`, held by #853; delegates to
/// `load_unload_station`.
pub(crate) unsafe fn load_station(
    state: *mut Service,
    world: *const World,
    loading: *const Loading,
    visits: *const Visits,
    out: *mut crate::services::CommandCost,
    temporary: *mut crate::services::CommandCost,
) {
    unsafe { load_unload_station(state, world, loading, visits, out, temporary) };
}

/// `LoadUnloadStation` after its empty-queue check.
// Out of line so the empty-queue check above stays inlined at the scheduler.
#[inline(never)]
unsafe fn load_unload_station_queue(
    state: *mut Service,
    mut node: *mut QueueEntry,
    c: &LoadingContext<'_>,
) {
    let l = c.l;
    let map = crate::map_func::World::new(unsafe { &*c.w.shared });
    let mut last_loading = None;
    /* Check if anything will be loaded at all. Otherwise we don't need to reserve either. */
    while !node.is_null() {
        let v = unsafe { VehicleRef::from_shell(loading_vehicles_value(node), &*l.vehicle) };
        if !v.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) {
            let newgrf = unsafe { &*l.vehicle }.newgrf();
            if map.types.assertions() {
                native_check!(v.load_unload_ticks(newgrf) != 0);
            }
            let ticks = v.load_unload_ticks(newgrf).wrapping_sub(1);
            (l.set_load_ticks)(v, ticks);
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
    node = unsafe { loading_vehicles_begin(state) };
    while !node.is_null() {
        let v = unsafe { VehicleRef::from_shell(loading_vehicles_value(node), &*l.vehicle) };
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
pub(crate) unsafe fn modify_rating(state: *mut Service, amount: i32) {
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let ge = unsafe { cp(state, cargo) };
        if unsafe { CargoFields::status(ge) }.any() {
            unsafe {
                (&raw mut (*ge).rating)
                    .write(clamp_to_u8(i64::from((*ge).rating) + i64::from(amount)));
            }
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDLoadingStation" ["probe"] => LoadingStation {
        native,
        base,
        state,
    };
    "OpenTTDStationExclusivity" ["probe"] => StationExclusivity {
        counter,
        exclusive,
    };
    "OpenTTDCargoCapacity" ["probe"] => CargoCapacity {
        owner,
        cargo,
    };
    "OpenTTDLoadingWait" ["probe"] => LoadingWait {
        lateness,
        wait,
    };
    "OpenTTDLoadingControl" ["probe"] => LoadingControl {
        ticks,
        unload_type,
        load_type,
        refit_cargo,
        refit,
        full_load,
        stop,
        gradual,
        improved,
    };
    "OpenTTDLoadingPart" ["probe"] => LoadingPart {
        cargo,
        unloading,
    };
    "OpenTTDStationCargo" ["station_service"] => CargoFields {
        max_waiting_cargo,
        status,
        time_since_pickup,
        rating,
        last_speed,
        last_age,
        amount_fract,
    };
    "OpenTTDStationFields" ["station_service"] => Fields {
        always_accepted,
        delete_ctr,
        time_since_load,
        time_since_unload,
        last_vehicle_type,
    };
    "OpenTTDStationServices" ["probe"] => World {
        as_station,
        graphs,
        station,
        station_owner,
        station_exclusivity,
        get,
        owner,
        pool_size,
        environment,
        facilities,
        is_station,
        town_statue,
        packet_available,
        rating_redraw,
        delete_station,

        append_packet,
        station_list_invalidation,

        mark_tiles,
        cargo_registry,
        shared,
    };
    "OpenTTDStationLinks" ["probe"] => Links {
        graphs,
        automatic_distribution,
        order_list,
        order_pool_size,
        goods_entry, get_or_create_data_cargo, station_resolver, vehicle_resolver,
    };
    "OpenTTDStationLoading" ["probe"] => Loading {
        cargo_capacity,
        control,
        create_payment,
        delete_payment,
        fill_percent_te_id,
        get_payment,
        part,
        set_cargo_unloading,
        set_load_ticks,
        set_loading_finished,
        set_stop,
        show_filling_percent,
        station_length_penalty,
        unload_type,
        update_filling_percent,
        vehicle,
        wait_observation,
    };
}

#[cfg(test)]
mod tests {
    use super::{create, destroy, load_unload_station, loading_vehicles_size};
    use crate::texteff::{INVALID_TE_ID, TextEffectID};
    use crate::vehicle::VehicleRef;
    use std::cell::{Cell, RefCell};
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
        static TE_ID: Cell<TextEffectID> = const { Cell::new(INVALID_TE_ID) };
    }
    extern "C" fn fill_percent_te_id(_: VehicleRef) -> *mut TextEffectID {
        TE_ID.with(Cell::as_ptr)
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
            fill_percent_te_id,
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
        assert_eq!(TE_ID.with(Cell::get), 77);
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
        let state = create();
        // SAFETY: `state` is a live owner; the empty queue returns before any table is read.
        unsafe {
            load_unload_station(state, null(), null(), null(), null_mut(), null_mut());
            assert_eq!(loading_vehicles_size(state), 0);
            destroy(state);
        }
    }
}
