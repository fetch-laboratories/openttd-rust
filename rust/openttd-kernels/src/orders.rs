/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Orders, order lists, order backups and timetables.
//!
//! The file holds the bodies of `order_cmd.cpp` and the members of `order_base.h` (orders,
//! order lists, the seven order commands, `ProcessOrders` and `UpdateOrderDest`),
//! `order_backup.cpp`, `timetable_cmd.cpp`, the order and unbunching members of
//! `vehicle.cpp` and `vehicle_base.h`, and `base_consist.cpp`. It also owns the records the
//! C++ shells read in place: `Order`, an `OrderList`'s record (`OrderList`, with its orders
//! in a `Vector`), the record of the old order pool (`OldOrderSaveLoadItem`), and the owners
//! of `BaseConsist`'s members (`Consist`) and the vehicle's order members (`VehicleOrders`).
//!
//! The order list pool is a `RustPool` whose slots hold each list's shell and record; the
//! record is bound by the shell's constructor and retired by its destructor, and does not
//! move while the list lives. A vehicle's `orders` link holds the record. Lists are made and
//! freed by the native shell's operations (`allocate_list`, `allocate_list_at`,
//! `delete_list`). `saveload/order_sl.rs` holds the chunks of the lists and the backups.
//!
//! The order backup pool is a process-wide [`PoolCore`] whose items are the `OrderBackup`
//! records themselves; no C++ shell exists. Every body goes by the slot a backup sits in,
//! which its `index` member does not always name ([`OrderBackup::index`]).
//!
//! Lifetime contract: every record, owner and shell a body reaches is live and serialized
//! by the game-state mutex for the synchronous entry. Each access to an aliased field is a
//! field-sized raw load or store at the original's observation point, and no Rust reference
//! to a native order, list, consist or backup survives a service call, mutation or reentry.
//! A handle that addresses a list's orders is resolved again after any call that can
//! replace the vehicle's list or grow its orders.

use crate::base_consist::{VehicleFlag, VehicleFlags};
use crate::bitmath_func::{assign_bit16, gb_u8, gb_u16, has_bit, sb_u8, sb_u16};
use crate::cargo_type::CargoType;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::game_state::GameState;
use crate::ground_vehicle::GroundVehicleFlags;
use crate::group_type::GroupID;
use crate::network_type::ClientID;
use crate::news_type::AdviceType;
use crate::order_backup::OrderBackupID;
use crate::order_type::{
    CloneOptions, DestinationID, IMPLICIT_ORDER_ONLY_CAP, MAX_VEH_ORDER_ID, ModifyOrderFlags,
    ModifyTimetableFlags, OrderConditionComparator, OrderConditionVariable, OrderDepotAction,
    OrderDepotActionFlag, OrderDepotActionFlags, OrderDepotTypeFlag, OrderDepotTypeFlags,
    OrderListID, OrderLoadType, OrderNonStopFlag, OrderNonStopFlags, OrderStopLocation, OrderType,
    OrderUnloadType, VehicleOrderID,
};
use crate::pool::{
    AllocationError, NativeOps, PoolConfig, PoolCore, PoolDescriptor, PoolId, TypedPool,
};
use crate::raw_field::{read_field, write_field};
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::services_assert::{native_assert, not_reached};
use crate::station_type::StationID;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_AIRCRAFT_NOT_ENOUGH_RANGE, STR_ERROR_CAN_T_ADD_ORDER,
    STR_ERROR_CAN_T_ADD_ORDER_SHARED, STR_ERROR_CAN_T_COPY_SHARE_ORDER, STR_ERROR_NO_BUOY,
    STR_ERROR_NO_MORE_SPACE_FOR_ORDERS, STR_ERROR_NO_RAIL_WAYPOINT, STR_ERROR_NO_ROAD_WAYPOINT,
    STR_ERROR_TIMETABLE_INCOMPLETE, STR_ERROR_TIMETABLE_NOT_STARTED,
    STR_ERROR_TIMETABLE_NOT_STOPPING_HERE, STR_ERROR_TIMETABLE_ONLY_WAIT_AT_STATIONS,
    STR_ERROR_TOO_MANY_ORDERS, STR_ERROR_UNBUNCHING_NO_CONDITIONAL,
    STR_ERROR_UNBUNCHING_NO_FULL_LOAD, STR_ERROR_UNBUNCHING_NO_UNBUNCHING_CONDITIONAL,
    STR_ERROR_UNBUNCHING_NO_UNBUNCHING_FULL_LOAD, STR_ERROR_UNBUNCHING_ONLY_ONE_ALLOWED,
    STR_NEWS_PLANE_USES_TOO_SHORT_RUNWAY, STR_NEWS_VEHICLE_HAS_DUPLICATE_ENTRY,
    STR_NEWS_VEHICLE_HAS_INVALID_ENTRY, STR_NEWS_VEHICLE_HAS_TOO_FEW_ORDERS,
    STR_NEWS_VEHICLE_HAS_VOID_ORDER,
};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use crate::timer_game_economy::EconomyDate;
use crate::timer_game_economy::EconomyTime;
use crate::timer_game_tick::{DAY_TICKS, INVALID_TICKS, TICKS_PER_SECOND, TickCounter, Ticks};
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::{OpenTTDVehicleShell, VehState, VehStates, VehicleRecord};
use crate::vehicle_gui::{VehicleInvalidateWindowData, get_window_class_for_vehicle_type};
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
    set_window_classes_dirty, set_window_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr;

/// Opaque live native `OrderList` shell; never dereferenced by Rust.
#[repr(C)]
pub struct NativeOrderList {
    _private: [u8; 0],
}

crate::abi::shared_records! {
    fn abi_record;
    /// `Order`: the members of one order, in `order_base.h`'s layout. The native `Order`
    /// derives from it, adds no data and keeps its member functions.
    #[derive(Clone, Copy)]
    "OpenTTDOrder" ["order"] => pub struct Order {
        /// The type of order + non-stop flags.
        pub r#type: u8,
        /// Load/unload types, depot order/action types.
        pub flags: u8,
        /// The destination of the order: a `DestinationID`'s base integer.
        pub dest: u16,
        /// Refit `CargoType`.
        pub refit_cargo: u8,
        /// How long in ticks to wait at the destination.
        pub wait_time: u16,
        /// How long in ticks the journey to this destination should take.
        pub travel_time: u16,
        /// How fast the vehicle may go on the way to the destination.
        pub max_speed: u16,
    }
    /// `std::vector<Order>`: an order list's or backup's orders. C++ reads `data` and
    /// `length` in place; every operation that changes them is a Rust body.
    ///
    /// Each of the `capacity` slots holds a live order for as long as the allocation lives:
    /// a slot past `length` keeps the order an erase or a shrinking resize left there, and is
    /// readable below `capacity`, because `DeleteUnreachedImplicitOrders` reads the former
    /// last order through a span it took before erasing. A slot a later resize exposes again
    /// holds the default order.
    "OpenTTDOrderVector" ["order"] => pub struct Vector {
        /// The first slot of the allocation; null while the vector has no capacity.
        pub data: *mut Order,
        /// `size()`: the number of stored orders.
        pub length: usize,
        /// `capacity()`: the number of allocated slots.
        pub capacity: usize,
    }
    /// `OrderList`'s members: the record beside a native `OrderList` shell, which binds it
    /// at its pool index from its constructor until its destructor. It stays at its address
    /// while the list lives, pool growth included.
    "OpenTTDOrderListRecord" ["order_list"] => pub struct OrderList {
        /// The native shell, which holds the pool identity.
        pub shell: *mut NativeOrderList => "OrderList *",
        /// NOSAVE: How many manually added orders are there in the list.
        pub num_manual_orders: u8,
        /// NOSAVE: Number of vehicles that share this order list.
        pub num_vehicles: u32,
        /// NOSAVE: Pointer to the first vehicle in the shared order chain, a native shell.
        pub first_shared: *mut OpenTTDVehicleShell => "Vehicle *",
        /// NOSAVE: Total timetabled duration of the order list.
        pub timetable_duration: i32,
        /// NOSAVE: Total (timetabled or not) duration of the order list.
        pub total_duration: i32,
        /// Orders of the order list.
        pub orders: Vector,
        /// The first order's one-based index in the old order pool, loaded before
        /// `SLV_ORDERS_OWNED_BY_ORDERLIST` and read once by `ORDL`'s pointer fixing.
        pub old_order_index: u32,
    }
    /// `OldOrderSaveLoadItem`: compatibility struct to allow saveload of pool-based orders.
    #[derive(Clone, Copy)]
    "OldOrderSaveLoadItem" ["old_order"] => pub struct OldOrderSaveLoadItem {
        /// This order's index (1-based).
        pub index: u32,
        /// The next order index (1-based).
        pub next: u32,
        /// The order data.
        pub order: Order => "Order",
    }
    /// `BaseConsist`'s members that Rust reads and writes: the various front vehicle
    /// properties that are preserved when autoreplacing, using order-backup or switching front
    /// engines within a consist.
    "OpenTTDConsistState" ["order"] => pub struct Consist {
        /// How many ticks have passed since this order started.
        pub current_order_time: i32,
        /// How many ticks late (or early if negative) this vehicle is.
        pub lateness_counter: i32,
        /// At what tick of `TimerGameTick::counter` the vehicle should start its timetable.
        pub timetable_start: u64,
        /// When the vehicle last left its unbunching depot.
        pub depot_unbunching_last_departure: u64,
        /// When the vehicle will next try to leave its unbunching depot.
        pub depot_unbunching_next_departure: u64,
        /// How many ticks for a single circumnavigation of the orders.
        pub round_trip_time: i32,
        /// The index to the current real (non-implicit) order.
        pub cur_real_order_index: u8,
        /// The index to the current implicit order.
        pub cur_implicit_order_index: u8,
        /// Used for gradual loading and other miscellaneous things (`VehicleFlags`).
        pub vehicle_flags: u16,
        /// The interval for (automatic) servicing; either in days or %.
        pub service_interval: u16,
    }
}

/// `Vehicle`'s order members.
#[repr(C)]
pub struct VehicleOrders {
    /// The current order (+ status, like: loading).
    pub current_order: MaybeUninit<Order>,
    /// Pointer to the order list for this vehicle: the record of a live `OrderList`, or null.
    /// While a save loads it holds the reference number until pointer fixing.
    pub orders: *mut OrderList,
    /// Pointer to the next vehicle that shares the order: a native `Vehicle` shell or null.
    pub next_shared: *mut OpenTTDVehicleShell,
    /// Pointer to the previous vehicle that shares the order: a native `Vehicle` shell or null.
    pub previous_shared: *mut OpenTTDVehicleShell,
}

/// `OrderBackup`: data for backing up an order of a vehicle so it can be restored after a
/// vehicle is rebuilt in the same depot. An item of the order backup pool, at a stable
/// address from its allocation until its deletion. Only Rust reads it.
#[repr(C)]
pub(crate) struct OrderBackup {
    /// `PoolItem::index`: the slot of a backup `OrderBackup::Backup` made, and 0 in a backup
    /// `BKOR` loaded, whatever its slot. The original's `new (index) OrderBackup()`
    /// value-initialises the object, which zeroes the index the pool had stored.
    pub(crate) index: OrderBackupID,
    /// `BaseConsist`'s members, besides `name`.
    pub(crate) consist: Consist,
    /// `BaseConsist::name`: name of vehicle.
    pub(crate) name: Vec<u8>,
    /// The user that requested the backup.
    pub(crate) user: u32,
    /// Tile of the depot where the order was changed.
    pub(crate) tile: TileIndex,
    /// The group the vehicle was part of.
    pub(crate) group: GroupID,
    /// Vehicle this vehicle was a clone of: the record of a live vehicle, or null. While a
    /// save loads it holds the reference number until pointer fixing.
    pub(crate) clone: *const VehicleRecord,
    /// The actual orders if the vehicle was not a clone.
    pub(crate) orders: Vector,
    /// The first order's one-based index in the old order pool, loaded before
    /// `SLV_ORDERS_OWNED_BY_ORDERLIST` and read once by `BKOR`'s pointer fixing.
    pub(crate) old_order_index: u32,
}

impl OrderBackup {
    /// `OrderBackup()`: the members' defaults, with `index` as the pool item's index.
    fn new(index: OrderBackupID) -> Self {
        Self {
            index,
            consist: Consist::new(),
            name: Vec::new(),
            user: 0,
            tile: TileIndex::INVALID_TILE,
            group: GroupID::Invalid,
            clone: ptr::null(),
            orders: Vector::new(),
            old_order_index: 0,
        }
    }
}

/// Storage C++ reads as arrays of live native objects: the C library's `realloc` and `free`,
/// which implicitly create the implicit-lifetime objects (`Order` and the records holding
/// it) their storage holds, as `std::vector`'s allocator does, on every target.
pub(crate) mod native_storage {
    use std::ffi::c_void;

    /// The layout of `count` values of `T`. A count whose size the target cannot address
    /// takes the allocator's failure path, as `std::vector`'s length check throws.
    fn layout<T>(count: usize) -> std::alloc::Layout {
        std::alloc::Layout::array::<T>(count)
            .unwrap_or_else(|_| std::alloc::handle_alloc_error(std::alloc::Layout::new::<T>()))
    }

    /// Storage for `count` values of `T`, uninitialised; null for no values. An allocation
    /// failure takes the allocator's failure path, as `std::vector`'s throw does.
    #[expect(unsafe_code, reason = "calls the C library allocator")]
    pub(crate) fn allocate<T>(count: usize) -> *mut T {
        // SAFETY: A null input makes `realloc` allocate.
        unsafe { reallocate(std::ptr::null_mut(), count) }
    }

    /// `realloc` of `ptr`, null or an allocation of this module, to `count` values of `T`,
    /// keeping the values that fit; null for no values.
    ///
    /// # Safety
    /// `ptr` is null or a live allocation of this module, which no address outlives.
    #[expect(unsafe_code, reason = "calls the C library allocator")]
    pub(crate) unsafe fn reallocate<T>(ptr: *mut T, count: usize) -> *mut T {
        unsafe extern "C" {
            #[link_name = "realloc"]
            fn c_realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
            #[link_name = "free"]
            fn c_free(ptr: *mut c_void);
        }
        if count == 0 {
            // SAFETY: The caller's live allocation or null.
            unsafe { c_free(ptr.cast()) };
            return std::ptr::null_mut();
        }
        let layout = layout::<T>(count);
        // `malloc`'s alignment serves every fundamental alignment, which `T`'s is.
        // SAFETY: The caller's live allocation or null.
        let storage = unsafe { c_realloc(ptr.cast(), layout.size()) }.cast::<T>();
        if storage.is_null() {
            std::alloc::handle_alloc_error(layout);
        }
        storage
    }

    /// `free`.
    ///
    /// # Safety
    /// `ptr` is null or a live allocation of this module, which no address outlives.
    #[expect(unsafe_code, reason = "calls the C library allocator")]
    pub(crate) unsafe fn free<T>(ptr: *mut T) {
        unsafe extern "C" {
            #[link_name = "free"]
            fn c_free(ptr: *mut c_void);
        }
        // SAFETY: The caller's live allocation or null.
        unsafe { c_free(ptr.cast()) };
    }
}

impl Vector {
    /// An empty vector, with no allocation.
    const fn new() -> Self {
        Self {
            data: ptr::null_mut(),
            length: 0,
            capacity: 0,
        }
    }
    /// `std::vector::data`: the first slot, null while the vector has no capacity.
    fn data(&self) -> *mut Order {
        self.data
    }
    /// `std::vector::reserve`: grow the allocation to hold `required` orders. A new
    /// allocation holds the stored orders followed by default orders; the old one is freed.
    #[expect(unsafe_code, reason = "allocates order storage and frees the old one")]
    unsafe fn reserve(&mut self, required: usize) {
        if required <= self.capacity {
            return;
        }
        // Match the original standard-library growth policy on supported targets.
        #[cfg(target_env = "msvc")]
        let capacity = required.max(self.capacity + self.capacity / 2);
        #[cfg(not(target_env = "msvc"))]
        let capacity = required.max(self.length + self.length.max(1));
        // SAFETY: This vector is live and exclusively borrowed.
        unsafe { self.reallocate(capacity) };
    }
    /// Move the stored orders to a new allocation of `capacity` slots, default orders past
    /// them, and free the old one.
    #[expect(unsafe_code, reason = "allocates order storage and frees the old one")]
    unsafe fn reallocate(&mut self, capacity: usize) {
        let storage = native_storage::allocate::<Order>(capacity);
        // SAFETY: The new allocation holds `capacity >= length` slots, and the old one
        // `length` stored orders; the two are distinct.
        unsafe {
            for index in 0..capacity {
                storage.add(index).write(Order::default());
            }
            if self.length != 0 {
                ptr::copy_nonoverlapping(self.data, storage, self.length);
            }
            self.free();
        }
        self.data = storage;
        self.capacity = capacity;
    }
    /// `std::vector::reserve` as the saveload handler calls it: an allocation of exactly
    /// `required` orders, unless the vector already holds that many.
    #[expect(unsafe_code, reason = "reallocates owned order storage")]
    unsafe fn reserve_exact(&mut self, required: usize) {
        if required > self.capacity {
            // SAFETY: This vector is live and exclusively borrowed.
            unsafe { self.reallocate(required) };
        }
    }
    /// Free the allocation, which no order address outlives.
    #[expect(unsafe_code, reason = "frees the order storage this vector allocated")]
    unsafe fn free(&mut self) {
        // SAFETY: `data` is null or the allocation `reallocate` made.
        unsafe { native_storage::free(self.data) };
    }
    /// `std::vector::resize`: a slot the vector grows over holds the default order.
    #[expect(unsafe_code, reason = "resizes owned order storage")]
    unsafe fn resize(&mut self, size: usize) {
        // SAFETY: This vector is live and exclusively borrowed for the resize.
        unsafe {
            self.reserve(size);
        }
        // Capacity slots keep their orders after a logical erasure until a later resize
        // exposes them again with the default value (the type's contract).
        for index in self.length..size {
            // SAFETY: `index` is below the capacity `reserve` guaranteed.
            unsafe { self.data.add(index).write(Order::default()) };
        }
        self.length = size;
    }
    /// `std::vector::emplace(begin + index, order)`, with `index` clamped to the end as
    /// `std::ranges::next` clamps it.
    #[expect(unsafe_code, reason = "shifts and writes orders in owned storage")]
    unsafe fn insert(&mut self, index: usize, order: Order) {
        let index = index.min(self.length);
        // SAFETY: After `reserve`, the shifted range and the inserted slot fit in capacity.
        unsafe {
            self.reserve(self.length + 1);
            ptr::copy(
                self.data().add(index),
                self.data().add(index + 1),
                self.length - index,
            );
            self.data().add(index).write(order);
        }
        self.length += 1;
    }
    /// `std::vector::erase(begin + index)` for an index below the length.
    #[expect(unsafe_code, reason = "shifts and shrinks orders in owned storage")]
    unsafe fn erase(&mut self, index: usize) {
        if index >= self.length {
            return;
        }
        // SAFETY: `index` is below the length, so the shifted tail lies within live Orders.
        unsafe {
            ptr::copy(
                self.data().add(index + 1),
                self.data().add(index),
                self.length - index - 1,
            );
            self.resize(self.length - 1);
        }
    }
    /// `std::rotate` of the order at `from` to `to`, both below the length.
    #[expect(unsafe_code, reason = "rotates orders within owned storage")]
    unsafe fn rotate(&mut self, from: usize, to: usize) {
        if from == to || from >= self.length || to >= self.length {
            return;
        }
        // SAFETY: `from` and `to` are below the length, so both ranges lie within live Orders.
        unsafe {
            let order = self.data().add(from).read();
            if from < to {
                ptr::copy(self.data().add(from + 1), self.data().add(from), to - from);
            } else {
                ptr::copy(self.data().add(to), self.data().add(to + 1), from - to);
            }
            self.data().add(to).write(order);
        }
    }
    /// `assign(first, first + length)` from `length` live orders outside this vector.
    #[expect(
        unsafe_code,
        reason = "resizes and copies source orders into owned storage"
    )]
    unsafe fn assign(&mut self, src: *const Order, length: usize) {
        // SAFETY: The caller supplies `length` live source Orders outside this storage.
        unsafe {
            self.resize(length);
            if length != 0 {
                ptr::copy_nonoverlapping(src, self.data(), length);
            }
        }
    }
    /// `std::move` of another vector's storage into this empty one.
    #[expect(unsafe_code, reason = "swaps owned storage with another live vector")]
    unsafe fn take(&mut self, other: *mut Self) {
        // Both owners are live and distinct, and no typed order address is used during the
        // move. Existing order lifetimes move with the allocation.
        // SAFETY: `other` is a distinct live vector; the swaps exchange its owned storage.
        unsafe {
            std::mem::swap(&mut self.data, &mut (*other).data);
            std::mem::swap(&mut self.length, &mut (*other).length);
            std::mem::swap(&mut self.capacity, &mut (*other).capacity);
        }
    }
}
impl Drop for Vector {
    #[expect(unsafe_code, reason = "frees the owned order storage")]
    fn drop(&mut self) {
        // SAFETY: No access remains when the owner of this vector is dropped.
        unsafe { self.free() };
    }
}

impl Consist {
    /// `BaseConsist()`: the members' defaults.
    const fn new() -> Self {
        Self {
            current_order_time: 0,
            lateness_counter: 0,
            timetable_start: 0,
            depot_unbunching_last_departure: 0,
            depot_unbunching_next_departure: 0,
            round_trip_time: 0,
            cur_real_order_index: 0,
            cur_implicit_order_index: 0,
            vehicle_flags: 0,
            service_interval: 0,
        }
    }
}

// The owner exports. Each owner is a live, uniquely owned shell allocation: C++ deletes
// each exactly once, after its last access, and frees no Rust allocation itself.

/// The `BaseConsist` owner, with the members' defaults.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_consist_new() -> *mut Consist {
    Box::into_raw(Box::new(Consist::new()))
}
/// Delete a `BaseConsist` owner.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_consist_delete(p: *mut Consist) {
    // SAFETY: C++ deletes each Rust-allocated owner exactly once, after its last access.
    unsafe {
        drop(Box::from_raw(p));
    }
}
/// `BaseConsist::ResetDepotUnbunching` for the C++ callers.
#[expect(unsafe_code, reason = "exports an unmangled unsafe C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_consist_reset(p: *mut Consist) {
    ConsistRef(p).reset_depot_unbunching();
}
/// The consist part of `BaseConsist::CopyConsistPropertiesFrom` for the C++ callers, which
/// copy `name` before it.
#[expect(unsafe_code, reason = "exports an unmangled unsafe C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_consist_copy(p: *mut Consist, src: *const Consist) {
    ConsistRef(p).copy_consist_properties_from(ConsistRef(src.cast_mut()));
}
/// The vehicle's order members, with the current order uninitialised until C++ constructs it.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_orders_new() -> *mut VehicleOrders {
    Box::into_raw(Box::new(VehicleOrders {
        current_order: MaybeUninit::uninit(),
        orders: ptr::null_mut(),
        next_shared: ptr::null_mut(),
        previous_shared: ptr::null_mut(),
    }))
}
/// Delete a vehicle's order members.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_orders_delete(p: *mut VehicleOrders) {
    // SAFETY: C++ deletes each Rust-allocated owner exactly once, after its last access.
    unsafe {
        drop(Box::from_raw(p));
    }
}
/// An `OrderList`'s record, with the members' defaults and no shell: the shell's
/// constructor publishes itself and binds the record.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_list_new() -> *mut OrderList {
    Box::into_raw(Box::new(OrderList {
        shell: ptr::null_mut(),
        num_manual_orders: 0,
        num_vehicles: 0,
        first_shared: ptr::null_mut(),
        timetable_duration: 0,
        total_duration: 0,
        orders: Vector::new(),
        old_order_index: 0,
    }))
}
/// Delete an `OrderList`'s record and its orders, after the shell retired it.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_order_list_delete(p: *mut OrderList) {
    // SAFETY: C++ deletes each Rust-allocated owner exactly once, after its last access.
    unsafe {
        drop(Box::from_raw(p));
    }
}
/// `std::vector::emplace` of a copy of `src`, which may alias one of its orders.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and inserts into a live vector"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_order_vector_insert(
    p: *mut Vector,
    index: usize,
    src: *const Order,
) {
    // Copy before reserve: the original's emplace permits its input to alias a live order.
    // SAFETY: C++ passes a live order.
    let order = unsafe { src.read() };
    // SAFETY: C++ passes the live unique owner for this call; no other reference exists.
    unsafe { (*p).insert(index, order) };
}
/// `std::vector::assign` from `length` live orders outside the vector.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and assigns a live vector"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_order_vector_assign(
    p: *mut Vector,
    src: *const Order,
    length: usize,
) {
    // SAFETY: C++ passes the live unique owner and `length` live source Orders outside it.
    unsafe { (*p).assign(src, length) };
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The orders table: the C++ bindings the bodies call, typed `noexcept` functions over IDs
    /// and shells. Pool operations allocate, delete or iterate a pool whose shells C++ still
    /// constructs. No Rust owner borrow spans a call, and a call that deletes a shell consumes
    /// it.
    "OpenTTDOrdersLeaves" ["orders"] => pub struct Leaves {
        /// `new OrderList()`: the new list's record.
        pub allocate_list: extern "C" fn() -> *mut OrderList,
        /// `new (OrderListID(index)) OrderList()`: the new list's record. The caller has
        /// tested the index against the pool's range and its free slot, so the allocation
        /// cannot fail.
        pub allocate_list_at: extern "C" fn(index: u16) -> *mut OrderList,
        /// `next_station.push_back(station)` on the output vector of the export of
        /// `GetNextStoppingStation`.
        pub append_station: unsafe extern "C" fn(next_station: *mut c_void, station: u16),
        /// The base vehicle table.
        pub base: &'static VehicleServices = &crate::test_tables::VEHICLE,
        /// `delete list`, given the list's shell.
        pub delete_list: unsafe extern "C" fn(list: *mut NativeOrderList),
        /// The depot table, for `Depot::GetIfValid`.
        pub depots: *const crate::depot_cmd::Services,
        /// `GetVehicleCannotUseStationReason(v, st)`.
        pub get_vehicle_cannot_use_station_reason: unsafe extern "C" fn(
            v: *mut OpenTTDVehicleShell,
            st: *const crate::station_type::BaseStation,
        ) -> u32,
        /// `InvalidateVehicleOrder(v, data)`.
        pub invalidate_vehicle_order: unsafe extern "C" fn(v: *mut OpenTTDVehicleShell, data: i32),
        /// `OrderList::CanAllocateItem()`.
        pub list_can_allocate_item: extern "C" fn() -> u8,
        /// `list->index` of a live list's shell.
        pub list_index: unsafe extern "C" fn(list: *const NativeOrderList) -> u16,
        /// `&_orderlist_pool.descriptor`: the order list pool's descriptor, Rust's own record.
        pub pool: *const *const PoolDescriptor,
        /// The vehicle scheduler's table: the controllers' tables and the vehicle pool.
        pub scheduler: *const crate::vehicle::scheduler::SchedulerServices,
        /// The station command table, for its station members and command services.
        pub station_commands: *const crate::station_cmd::CommandServicesTable,
        /// The vehicle transaction table, for `IsUniqueVehicleName` and `Vehicle::name`.
        pub vehicle_transactions: *const crate::vehicle_transactions::TransactionServices,
        /// `Waypoint::GetIfValid(index)`, null where invalid (#634).
        pub waypoint_get_if_valid: extern "C" fn(index: u16) -> *mut crate::station_type::BaseStation,
    }
}

/// Typed view of the order list pool: its slots hold each list's shell and record.
pub(crate) type Pool = crate::pool::TypedPool<OrderListID, OrderList, NativeOrderList>;

/// The process-wide tables a body reads through `Leaves`.
impl Leaves {
    /// The order list pool, read in place.
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    pub(crate) fn pool(&self) -> Pool {
        // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
    /// The shared table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    pub(crate) fn shared(&self) -> &'static crate::services::Services {
        // SAFETY: The base table names its process-lifetime maintenance and shared tables.
        unsafe { &*(*self.base.maintenance).shared }
    }
    /// The vehicle maintenance table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn maintenance(&self) -> &'static crate::vehicle::maintenance::Services {
        // SAFETY: As `shared`.
        unsafe { &*self.base.maintenance }
    }
    /// The vehicle resolver table, which reads the members still stored in C++.
    fn newgrf(&self) -> &'static crate::newgrf_vehicle::Services {
        self.base.newgrf()
    }
    /// The vehicle scheduler table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    pub(crate) fn scheduler(&self) -> &'static crate::vehicle::scheduler::SchedulerServices {
        // SAFETY: The table names the process-lifetime scheduler table.
        unsafe { &*self.scheduler }
    }
    /// The station command table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn station_commands(&self) -> &'static crate::station_cmd::CommandServicesTable {
        // SAFETY: The process-lifetime station command table.
        unsafe { &*self.station_commands }
    }
    /// The command services.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn commands(&self) -> &'static crate::services::CommandServices {
        // SAFETY: The station command table names the process-lifetime command table.
        unsafe { &*self.station_commands().command }
    }
    /// The native `CommandCost` at `out`, written through the shared cost services.
    #[expect(unsafe_code, reason = "reads the process-lifetime cost table")]
    fn cost(&self, out: *mut CommandCost) -> Cost<'static> {
        // SAFETY: The station command table names the process-lifetime cost table.
        Cost(out, unsafe { &*self.station_commands().cost })
    }
    /// The depot table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn depots(&self) -> &'static crate::depot_cmd::Services {
        // SAFETY: The table names the process-lifetime depot table.
        unsafe { &*self.depots }
    }
    /// The vehicle transaction table.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn vehicle_transactions(&self) -> &'static crate::vehicle_transactions::TransactionServices {
        // SAFETY: The table names the process-lifetime transaction table.
        unsafe { &*self.vehicle_transactions }
    }
    /// The company table, for the network flags.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn company(&self) -> &'static crate::company::Services {
        // SAFETY: The command table returns the process-lifetime company table.
        unsafe { &*(((self.shared().command_post)().command)().company)() }
    }
    /// `_networking`.
    pub(crate) fn networking(&self) -> bool {
        (self.company().finance.networking)()
    }
    /// `_network_server`.
    pub(crate) fn network_server(&self) -> bool {
        (self.company().network_server)()
    }
    /// The station catchment table, for `Station::GetIfValid`.
    #[expect(unsafe_code, reason = "reads the process-lifetime service table")]
    fn catchment(&self) -> &'static crate::station::CatchmentServices {
        // SAFETY: The shared getter returns the process-lifetime catchment table.
        unsafe { &*(self.shared().station_catchment)() }
    }
    /// The vehicle visit table.
    fn visits(&self) -> &'static crate::vehicle::visits::Services {
        self.base.visits()
    }
}

/// `Vehicle::GetIfValid(index)`.
pub(crate) fn vehicle_get_if_valid(index: VehicleID, s: &Leaves) -> Option<VehicleRef> {
    crate::vehicle_base::get_if_valid(s.scheduler().pool(), index)
}

/// The record of a live non-null vehicle shell.
#[expect(unsafe_code, reason = "reads a live vehicle shell record")]
fn record(shell: *mut OpenTTDVehicleShell, s: &Leaves) -> VehicleRef {
    // SAFETY: Each caller passes a live non-null `Vehicle` shell of the serialized game.
    unsafe { VehicleRef::from_shell(shell, s.base) }
}

/// The record of a vehicle shell, `None` for null.
fn record_if(shell: *mut OpenTTDVehicleShell, s: &Leaves) -> Option<VehicleRef> {
    (!shell.is_null()).then(|| record(shell, s))
}

/// The consist owner of a live vehicle record.
#[expect(
    unsafe_code,
    reason = "field-sized read of a vehicle's consist pointer"
)]
pub(crate) fn consist(v: VehicleRef) -> ConsistRef {
    ConsistRef(read_field!(v.0.as_ptr(), consist))
}

/// The order members of a live vehicle record.
#[expect(unsafe_code, reason = "field-sized read of a vehicle's orders pointer")]
fn vehicle_orders(v: VehicleRef) -> *mut VehicleOrders {
    read_field!(v.0.as_ptr(), orders)
}

/// `BaseConsist`'s members in a live `Consist` owner, read and written in place.
#[derive(Clone, Copy)]
pub(crate) struct ConsistRef(*mut Consist);

impl ConsistRef {
    /// `current_order_time`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn current_order_time(self) -> i32 {
        read_field!(self.0, current_order_time)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_current_order_time(self, value: i32) {
        write_field!(self.0, current_order_time, value);
    }
    /// `lateness_counter`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn lateness_counter(self) -> i32 {
        read_field!(self.0, lateness_counter)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_lateness_counter(self, value: i32) {
        write_field!(self.0, lateness_counter, value);
    }
    /// `timetable_start`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn timetable_start(self) -> u64 {
        read_field!(self.0, timetable_start)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_timetable_start(self, value: u64) {
        write_field!(self.0, timetable_start, value);
    }
    /// `depot_unbunching_last_departure`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn depot_unbunching_last_departure(self) -> u64 {
        read_field!(self.0, depot_unbunching_last_departure)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_depot_unbunching_last_departure(self, value: u64) {
        write_field!(self.0, depot_unbunching_last_departure, value);
    }
    /// `depot_unbunching_next_departure`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn depot_unbunching_next_departure(self) -> u64 {
        read_field!(self.0, depot_unbunching_next_departure)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_depot_unbunching_next_departure(self, value: u64) {
        write_field!(self.0, depot_unbunching_next_departure, value);
    }
    /// `round_trip_time`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn round_trip_time(self) -> i32 {
        read_field!(self.0, round_trip_time)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_round_trip_time(self, value: i32) {
        write_field!(self.0, round_trip_time, value);
    }
    /// `cur_real_order_index`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn cur_real_order_index(self) -> VehicleOrderID {
        VehicleOrderID::from_base(read_field!(self.0, cur_real_order_index))
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_cur_real_order_index(self, value: VehicleOrderID) {
        write_field!(self.0, cur_real_order_index, value.base());
    }
    /// `cur_implicit_order_index`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn cur_implicit_order_index(self) -> VehicleOrderID {
        VehicleOrderID::from_base(read_field!(self.0, cur_implicit_order_index))
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_cur_implicit_order_index(self, value: VehicleOrderID) {
        write_field!(self.0, cur_implicit_order_index, value.base());
    }
    /// `vehicle_flags`.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn vehicle_flags(self) -> VehicleFlags {
        VehicleFlags::from_base(read_field!(self.0, vehicle_flags))
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_vehicle_flags(self, value: VehicleFlags) {
        write_field!(self.0, vehicle_flags, value.base());
    }
    /// `service_interval`: the interval for (automatic) servicing; either in days or %.
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn service_interval(self) -> u16 {
        read_field!(self.0, service_interval)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live consist owner")]
    pub(crate) fn set_service_interval(self, value: u16) {
        write_field!(self.0, service_interval, value);
    }

    /// `BaseConsist::ResetDepotUnbunching`: resets all the data used for depot unbunching.
    pub(crate) fn reset_depot_unbunching(self) {
        self.set_depot_unbunching_last_departure(0);
        self.set_depot_unbunching_next_departure(0);
        self.set_round_trip_time(0);
    }

    /// `BaseConsist::CopyConsistPropertiesFrom`, for the members this owner holds: copy
    /// properties of other `BaseConsist`. The callers copy `name` before these members.
    pub(crate) fn copy_consist_properties_from(self, src: Self) {
        if ptr::eq(self.0, src.0) {
            return;
        }

        self.set_current_order_time(src.current_order_time());
        self.set_lateness_counter(src.lateness_counter());
        self.set_timetable_start(src.timetable_start());

        self.set_service_interval(src.service_interval());

        self.set_cur_real_order_index(src.cur_real_order_index());
        self.set_cur_implicit_order_index(src.cur_implicit_order_index());

        if src.vehicle_flags().test(VehicleFlag::TimetableStarted) {
            self.set_vehicle_flags(self.vehicle_flags().set(VehicleFlag::TimetableStarted));
        }
        if src.vehicle_flags().test(VehicleFlag::AutofillTimetable) {
            self.set_vehicle_flags(self.vehicle_flags().set(VehicleFlag::AutofillTimetable));
        }
        if src
            .vehicle_flags()
            .test(VehicleFlag::AutofillPreserveWaitTime)
        {
            self.set_vehicle_flags(
                self.vehicle_flags()
                    .set(VehicleFlag::AutofillPreserveWaitTime),
            );
        }
        if src
            .vehicle_flags()
            .test(VehicleFlag::ServiceIntervalIsPercent)
            != self
                .vehicle_flags()
                .test(VehicleFlag::ServiceIntervalIsPercent)
        {
            self.set_vehicle_flags(
                self.vehicle_flags()
                    .flip(VehicleFlag::ServiceIntervalIsPercent),
            );
        }
        if src
            .vehicle_flags()
            .test(VehicleFlag::ServiceIntervalIsCustom)
        {
            self.set_vehicle_flags(
                self.vehicle_flags()
                    .set(VehicleFlag::ServiceIntervalIsCustom),
            );
        }
    }
}

/// `BaseConsist::ResetDepotUnbunching` on a vehicle: resets all the data used for depot
/// unbunching.
pub(crate) fn reset_depot_unbunching(v: VehicleRef) {
    consist(v).reset_depot_unbunching();
}

impl Default for Order {
    /// `Order()`: the members' defaults.
    fn default() -> Self {
        Self {
            r#type: 0,
            flags: 0,
            dest: 0,
            refit_cargo: CargoType::CARGO_NO_REFIT.base(),
            wait_time: 0,
            travel_time: 0,
            max_speed: u16::MAX,
        }
    }
}

impl Order {
    /// `Order(type, flags, dest)`: the given members and the defaults of the others.
    pub(crate) fn new(r#type: u8, flags: u8, dest: DestinationID) -> Self {
        Self {
            r#type,
            flags,
            dest: dest.base(),
            ..Self::default()
        }
    }
    /// This order, written in place for as long as it is borrowed.
    pub(crate) fn edit(&mut self) -> OrderRef {
        OrderRef(ptr::from_mut(self))
    }
    /// This order, read in place for as long as it is borrowed.
    #[expect(unsafe_code, reason = "views a borrowed order")]
    pub(crate) fn view(&self) -> OrderView<'_> {
        // SAFETY: The borrow keeps the order live and unchanged for the view's lifetime.
        unsafe { OrderView::of(ptr::from_ref(self)) }
    }
}

/// A live `Order` read in place, such as `Vehicle::current_order`: each getter loads only
/// the members its `order_base.h` getter reads, when it is called. A view of a borrowed
/// order lives no longer than the borrow.
#[derive(Clone, Copy)]
pub(crate) struct OrderView<'a>(*const Order, std::marker::PhantomData<&'a Order>);

impl OrderView<'_> {
    /// View the order at `order`.
    ///
    /// # Safety
    /// `order` is a live, initialized `Order` of the serialized game state for every read
    /// made through the view.
    #[expect(unsafe_code, reason = "caller upholds the live order contract")]
    pub(crate) unsafe fn of(order: *const Order) -> Self {
        Self(order, std::marker::PhantomData)
    }
    /// The order's address, for its in-place writers.
    pub(crate) fn as_ptr(self) -> *const Order {
        self.0
    }
    /// `Order::IsType`: check whether this order is of the given type.
    #[inline]
    pub(crate) fn is_type(self, r#type: OrderType) -> bool {
        self.get_type() == r#type
    }
    /// `Order::GetType`: get the type of order of this order.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn get_type(self) -> OrderType {
        OrderType::from_underlying(gb_u8(read_field!(self.0, r#type), 0, 4))
    }
    /// `Order::IsGotoOrder`: is this a 'goto' order with a real destination? True if the type
    /// is either `OT_GOTO_WAYPOINT`, `OT_GOTO_DEPOT` or `OT_GOTO_STATION`.
    #[inline]
    pub(crate) fn is_goto_order(self) -> bool {
        self.is_type(OrderType::OT_GOTO_WAYPOINT)
            || self.is_type(OrderType::OT_GOTO_DEPOT)
            || self.is_type(OrderType::OT_GOTO_STATION)
    }
    /// `Order::GetDestination`: gets the destination of this order.
    ///
    /// Precondition: `IsType(OT_GOTO_WAYPOINT) || IsType(OT_GOTO_DEPOT) ||
    /// IsType(OT_GOTO_STATION)`.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn get_destination(self) -> DestinationID {
        DestinationID::from_base(read_field!(self.0, dest))
    }
    /// `Order::IsRefit`: is this order a refit order.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn is_refit(self) -> bool {
        let refit_cargo = read_field!(self.0, refit_cargo);
        CargoType::from_base(refit_cargo) < CargoType::NUM_CARGO
            || CargoType::from_base(refit_cargo) == CargoType::CARGO_AUTO_REFIT
    }
    /// `Order::IsAutoRefit`: is this order a auto-refit order.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn is_auto_refit(self) -> bool {
        CargoType::from_base(read_field!(self.0, refit_cargo)) == CargoType::CARGO_AUTO_REFIT
    }
    /// `Order::GetRefitCargo`: get the cargo to to refit to.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn refit_cargo(self) -> CargoType {
        CargoType::from_base(read_field!(self.0, refit_cargo))
    }
    /// `Order::IsFullLoadOrder`: is this order a `OrderLoadType::FullLoad` or
    /// `OrderLoadType::FullLoadAny`?
    #[inline]
    pub(crate) fn is_full_load(self) -> bool {
        let r#type = self.load_type();
        r#type == OrderLoadType::FullLoad || r#type == OrderLoadType::FullLoadAny
    }
    /// `Order::GetLoadType`: how must the consist be loaded?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn load_type(self) -> OrderLoadType {
        OrderLoadType::from_underlying(gb_u8(read_field!(self.0, flags), 4, 3))
    }
    /// `Order::GetUnloadType`: how must the consist be unloaded?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn unload_type(self) -> OrderUnloadType {
        OrderUnloadType::from_underlying(gb_u8(read_field!(self.0, flags), 0, 3))
    }
    /// `Order::GetNonStopType`: at which stations must we stop?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn get_non_stop_type(self) -> OrderNonStopFlags {
        OrderNonStopFlags::from_base(gb_u8(read_field!(self.0, r#type), 6, 2))
    }
    /// `Order::GetStopLocation`: where must we stop at the platform?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn stop_location(self) -> OrderStopLocation {
        OrderStopLocation::from_underlying(gb_u8(read_field!(self.0, r#type), 4, 2))
    }
    /// `Order::GetDepotOrderType`: what caused us going to the depot?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn get_depot_order_type(self) -> OrderDepotTypeFlags {
        OrderDepotTypeFlags::from_base(gb_u8(read_field!(self.0, flags), 0, 3))
    }
    /// `Order::GetDepotActionType`: what are we going to do when in the depot.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn get_depot_action_type(self) -> OrderDepotActionFlags {
        OrderDepotActionFlags::from_base(gb_u8(read_field!(self.0, flags), 3, 4))
    }
    /// `Order::GetConditionVariable`: what variable do we have to compare?
    #[inline]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the five bits of `GB(dest, 11, 5)`"
    )]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn condition_variable(self) -> OrderConditionVariable {
        // `GB` of the 16-bit destination's top five bits always fits the `uint8_t` enum.
        OrderConditionVariable::from_underlying(gb_u16(read_field!(self.0, dest), 11, 5) as u8)
    }
    /// `Order::GetConditionComparator`: what is the comparator to use?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn condition_comparator(self) -> OrderConditionComparator {
        OrderConditionComparator::from_underlying(gb_u8(read_field!(self.0, r#type), 5, 3))
    }
    /// `Order::GetConditionSkipToOrder`: get the order to skip to.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn condition_skip_to_order(self) -> VehicleOrderID {
        VehicleOrderID::from_base(read_field!(self.0, flags))
    }
    /// `Order::GetConditionValue`: get the value to base the skip on.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn condition_value(self) -> u16 {
        gb_u16(read_field!(self.0, dest), 0, 11)
    }
    /// `Order::IsWaitTimetabled`: does this order have an explicit wait time set?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn is_wait_timetabled(self) -> bool {
        if self.is_type(OrderType::OT_CONDITIONAL) {
            read_field!(self.0, wait_time) > 0
        } else {
            has_bit(read_field!(self.0, flags), 3)
        }
    }
    /// `Order::IsTravelTimetabled`: does this order have an explicit travel time set?
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn is_travel_timetabled(self) -> bool {
        if self.is_type(OrderType::OT_CONDITIONAL) {
            read_field!(self.0, travel_time) > 0
        } else {
            has_bit(read_field!(self.0, flags), 7)
        }
    }
    /// `Order::GetTimetabledWait`: get the time in ticks a vehicle should wait at the
    /// destination or 0 if it's not timetabled.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn timetabled_wait(self) -> u16 {
        if self.is_wait_timetabled() {
            read_field!(self.0, wait_time)
        } else {
            0
        }
    }
    /// `Order::GetTimetabledTravel`: get the time in ticks a vehicle should take to reach the
    /// destination or 0 if it's not timetabled.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn timetabled_travel(self) -> u16 {
        if self.is_travel_timetabled() {
            read_field!(self.0, travel_time)
        } else {
            0
        }
    }
    /// `Order::GetWaitTime`: get the time in ticks a vehicle will probably wait at the
    /// destination (timetabled or not).
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn wait_time(self) -> u16 {
        read_field!(self.0, wait_time)
    }
    /// `Order::GetTravelTime`: get the time in ticks a vehicle will probably take to reach the
    /// destination (timetabled or not).
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn travel_time(self) -> u16 {
        read_field!(self.0, travel_time)
    }
    /// `Order::GetMaxSpeed`: get the maxmimum speed in km-ish/h a vehicle is allowed to reach
    /// on the way to the destination.
    #[inline]
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `Order::IsCompletelyTimetabled`: checks if `travel_time` and `wait_time` apply to this
    /// order and if they are timetabled.
    pub(crate) fn is_completely_timetabled(self) -> bool {
        if !self.is_travel_timetabled() && !self.is_type(OrderType::OT_CONDITIONAL) {
            return false;
        }
        if !self.is_wait_timetabled()
            && self.is_type(OrderType::OT_GOTO_STATION)
            && !self
                .get_non_stop_type()
                .test(OrderNonStopFlag::NoDestination)
        {
            return false;
        }
        true
    }
    /// `Order::Equals`: does this order have the same type, flags and destination?
    #[expect(unsafe_code, reason = "field-sized read of a live order")]
    pub(crate) fn equals(self, other: OrderView<'_>) -> bool {
        /* In case of go to nearest depot orders we need "only" compare the flags
         * with the other and not the nearest depot order bit or the actual
         * destination because those get clear/filled in during the order
         * evaluation. If we do not do this the order will continuously be seen as
         * a different order and it will try to find a "nearest depot" every tick. */
        if (self.is_type(OrderType::OT_GOTO_DEPOT)
            && read_field!(self.0, r#type) == read_field!(other.0, r#type))
            && (self
                .get_depot_action_type()
                .test(OrderDepotActionFlag::NearestDepot)
                || other
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::NearestDepot))
        {
            return self.get_depot_order_type() == other.get_depot_order_type()
                && self
                    .get_depot_action_type()
                    .reset(OrderDepotActionFlag::NearestDepot)
                    == other
                        .get_depot_action_type()
                        .reset(OrderDepotActionFlag::NearestDepot);
        }

        read_field!(self.0, r#type) == read_field!(other.0, r#type)
            && read_field!(self.0, flags) == read_field!(other.0, flags)
            && read_field!(self.0, dest) == read_field!(other.0, dest)
    }
    /// `Order::MapOldOrder`: pack this order into a 16 bits integer as close to the TTD
    /// representation as possible.
    pub(crate) fn map_old_order(self) -> u16 {
        let mut order = u16::from(self.get_type().to_underlying());
        match self.get_type() {
            OrderType::OT_GOTO_STATION => {
                if self.unload_type() == OrderUnloadType::Unload {
                    crate::bitmath_func::set_bit16(&mut order, 5);
                }
                if self.is_full_load() {
                    crate::bitmath_func::set_bit16(&mut order, 6);
                }
                if self
                    .get_non_stop_type()
                    .test(OrderNonStopFlag::NoIntermediate)
                {
                    crate::bitmath_func::set_bit16(&mut order, 7);
                }
                order |= gb_u16(self.get_destination().base(), 0, 8) << 8;
            }
            OrderType::OT_GOTO_DEPOT => {
                if !self
                    .get_depot_order_type()
                    .test(OrderDepotTypeFlag::PartOfOrders)
                {
                    crate::bitmath_func::set_bit16(&mut order, 6);
                }
                crate::bitmath_func::set_bit16(&mut order, 7);
                order |= gb_u16(self.get_destination().base(), 0, 8) << 8;
            }
            OrderType::OT_LOADING => {
                if self.is_full_load() {
                    crate::bitmath_func::set_bit16(&mut order, 6);
                }
                /* If both "no load" and "no unload" are set, return nothing order instead */
                if self.load_type() == OrderLoadType::NoLoad
                    && self.unload_type() == OrderUnloadType::NoUnload
                {
                    order = u16::from(OrderType::OT_NOTHING.to_underlying());
                }
            }
            _ => {}
        }
        order
    }
    /// `Order::ShouldStopAtStation`: check whether the given vehicle should stop at the given
    /// station based on this order and the non-stop settings. `last_station_visited` is the
    /// vehicle's `last_station_visited`.
    pub(crate) fn should_stop_at_station(
        self,
        last_station_visited: StationID,
        station: StationID,
    ) -> bool {
        let is_dest_station =
            self.is_type(OrderType::OT_GOTO_STATION) && self.get_destination() == station;

        (!self.is_type(OrderType::OT_GOTO_DEPOT)
            || self.get_depot_order_type().test(OrderDepotTypeFlag::PartOfOrders))
            // Do stop only when we've not just been there
            && last_station_visited != station
            /* Finally do stop when there is no non-stop flag set for this type of station. */
            && !self.get_non_stop_type().test(if is_dest_station {
                OrderNonStopFlag::NoDestination
            } else {
                OrderNonStopFlag::NoIntermediate
            })
    }
    /// `Order::CanLoadOrUnload`.
    pub(crate) fn can_load_or_unload(self) -> bool {
        (self.is_type(OrderType::OT_GOTO_STATION) || self.is_type(OrderType::OT_IMPLICIT))
            && !self
                .get_non_stop_type()
                .test(OrderNonStopFlag::NoDestination)
            && (self.load_type() != OrderLoadType::NoLoad
                || self.unload_type() != OrderUnloadType::NoUnload)
    }
    /// `Order::CanLeaveWithCargo`: a vehicle can leave the current station with cargo if:
    /// 1. it can load cargo here OR
    /// 2. (a) it could leave the last station with cargo AND
    ///    (b) it doesn't have to unload all cargo here.
    pub(crate) fn can_leave_with_cargo(self, has_cargo: bool) -> bool {
        self.load_type() != OrderLoadType::NoLoad
            || (has_cargo
                && self.unload_type() != OrderUnloadType::Unload
                && self.unload_type() != OrderUnloadType::Transfer)
    }
    /// A copy of the whole order, where the original copies it.
    #[expect(unsafe_code, reason = "reads a copy of the live order")]
    pub(crate) fn copied(self) -> Order {
        // SAFETY: The view names a live order; the copy creates no reference.
        unsafe { self.0.read() }
    }
}

/// A live `Order` written in place: a list's order or a vehicle's `current_order`. Each
/// setter writes only the members its `order_base.h` or `order_cmd.cpp` setter writes.
#[derive(Clone, Copy)]
pub(crate) struct OrderRef(*mut Order);

#[expect(
    unsafe_code,
    reason = "in-place order writes and caller-checked constructor"
)]
impl OrderRef {
    /// Write the order at `order` in place.
    ///
    /// # Safety
    /// As [`OrderView::of`], and `order` is writable.
    pub(crate) unsafe fn of(order: *mut Order) -> Self {
        Self(order)
    }
    /// This order, read in place.
    pub(crate) fn view(self) -> OrderView<'static> {
        // SAFETY: The handle names a live order.
        unsafe { OrderView::of(self.0) }
    }
    /// `Order::Free`: 'Free' the order. Only use on `current_order` vehicle orders!
    pub(crate) fn free(self) {
        write_field!(self.0, r#type, OrderType::OT_NOTHING.to_underlying());
        write_field!(self.0, flags, 0);
        write_field!(self.0, dest, 0);
    }
    /// `Order::MakeGoToStation`: makes this order a Go To Station order.
    pub(crate) fn make_go_to_station(self, destination: StationID) {
        write_field!(self.0, r#type, OrderType::OT_GOTO_STATION.to_underlying());
        write_field!(self.0, flags, 0);
        write_field!(self.0, dest, destination.base());
    }
    /// `Order::MakeGoToDepot`: makes this order a Go To Depot order. `order` says whether it
    /// is a 'default' order or an overridden vehicle order, `non_stop_type` how to get to the
    /// depot, `action` what to do in the depot and `cargo` the cargo type to change to.
    pub(crate) fn make_go_to_depot(
        self,
        destination: DestinationID,
        order: OrderDepotTypeFlags,
        non_stop_type: OrderNonStopFlags,
        action: OrderDepotActionFlags,
        cargo: CargoType,
    ) {
        write_field!(self.0, r#type, OrderType::OT_GOTO_DEPOT.to_underlying());
        self.set_depot_order_type(order);
        self.set_depot_action_type(action);
        self.set_non_stop_type(non_stop_type);
        write_field!(self.0, dest, destination.base());
        self.set_refit(cargo);
    }
    /// `Order::MakeGoToWaypoint`: makes this order a Go To Waypoint order.
    pub(crate) fn make_go_to_waypoint(self, destination: StationID) {
        write_field!(self.0, r#type, OrderType::OT_GOTO_WAYPOINT.to_underlying());
        write_field!(self.0, flags, 0);
        write_field!(self.0, dest, destination.base());
    }
    /// `Order::MakeLoading`: makes this order a Loading order. `ordered` says whether this is
    /// an ordered stop.
    pub(crate) fn make_loading(self, ordered: bool) {
        write_field!(self.0, r#type, OrderType::OT_LOADING.to_underlying());
        if !ordered {
            write_field!(self.0, flags, 0);
        }
    }
    /// `Order::MakeLeaveStation`: makes this order a Leave Station order.
    pub(crate) fn make_leave_station(self) {
        write_field!(self.0, r#type, OrderType::OT_LEAVESTATION.to_underlying());
        write_field!(self.0, flags, 0);
    }
    /// `Order::MakeDummy`: makes this order a Dummy order.
    pub(crate) fn make_dummy(self) {
        write_field!(self.0, r#type, OrderType::OT_DUMMY.to_underlying());
        write_field!(self.0, flags, 0);
    }
    /// `Order::MakeConditional`: makes this order an conditional order. `order` is the order
    /// to jump to.
    pub(crate) fn make_conditional(self, order: VehicleOrderID) {
        write_field!(self.0, r#type, OrderType::OT_CONDITIONAL.to_underlying());
        write_field!(self.0, flags, order.base());
        write_field!(self.0, dest, 0);
    }
    /// `Order::MakeImplicit`: makes this order an implicit order.
    pub(crate) fn make_implicit(self, destination: StationID) {
        write_field!(self.0, r#type, OrderType::OT_IMPLICIT.to_underlying());
        write_field!(self.0, dest, destination.base());
    }
    /// `Order::SetDestination`: sets the destination of this order.
    pub(crate) fn set_destination(self, destination: DestinationID) {
        write_field!(self.0, dest, destination.base());
    }
    /// `Order::SetRefit`: make this depot/station order also a refit order.
    pub(crate) fn set_refit(self, cargo: CargoType) {
        write_field!(self.0, refit_cargo, cargo.base());
    }
    /// `Order::SetLoadType`: set how the consist must be loaded.
    pub(crate) fn set_load_type(self, load_type: OrderLoadType) {
        let mut flags = read_field!(self.0, flags);
        sb_u8(&mut flags, 4, 3, load_type.to_underlying());
        write_field!(self.0, flags, flags);
    }
    /// `Order::SetUnloadType`: set how the consist must be unloaded.
    pub(crate) fn set_unload_type(self, unload_type: OrderUnloadType) {
        let mut flags = read_field!(self.0, flags);
        sb_u8(&mut flags, 0, 3, unload_type.to_underlying());
        write_field!(self.0, flags, flags);
    }
    /// `Order::SetNonStopType`: set whether we must stop at stations or not.
    pub(crate) fn set_non_stop_type(self, non_stop_type: OrderNonStopFlags) {
        let mut r#type = read_field!(self.0, r#type);
        sb_u8(&mut r#type, 6, 2, non_stop_type.base());
        write_field!(self.0, r#type, r#type);
    }
    /// `Order::SetStopLocation`: set where we must stop at the platform.
    pub(crate) fn set_stop_location(self, stop_location: OrderStopLocation) {
        let mut r#type = read_field!(self.0, r#type);
        sb_u8(&mut r#type, 4, 2, stop_location.to_underlying());
        write_field!(self.0, r#type, r#type);
    }
    /// `Order::SetDepotOrderType`: set the cause to go to the depot.
    pub(crate) fn set_depot_order_type(self, depot_order_type: OrderDepotTypeFlags) {
        let mut flags = read_field!(self.0, flags);
        sb_u8(&mut flags, 0, 3, depot_order_type.base());
        write_field!(self.0, flags, flags);
    }
    /// `Order::SetDepotActionType`: set what we are going to do in the depot.
    pub(crate) fn set_depot_action_type(self, depot_service_type: OrderDepotActionFlags) {
        let mut flags = read_field!(self.0, flags);
        sb_u8(&mut flags, 3, 4, depot_service_type.base());
        write_field!(self.0, flags, flags);
    }
    /// `Order::SetConditionVariable`: set variable we have to compare.
    pub(crate) fn set_condition_variable(self, condition_variable: OrderConditionVariable) {
        let mut dest = read_field!(self.0, dest);
        sb_u16(
            &mut dest,
            11,
            5,
            u16::from(condition_variable.to_underlying()),
        );
        write_field!(self.0, dest, dest);
    }
    /// `Order::SetConditionComparator`: set the comparator to use.
    pub(crate) fn set_condition_comparator(self, condition_comparator: OrderConditionComparator) {
        let mut r#type = read_field!(self.0, r#type);
        sb_u8(&mut r#type, 5, 3, condition_comparator.to_underlying());
        write_field!(self.0, r#type, r#type);
    }
    /// `Order::SetConditionSkipToOrder`: get the order to skip to.
    pub(crate) fn set_condition_skip_to_order(self, order_id: VehicleOrderID) {
        write_field!(self.0, flags, order_id.base());
    }
    /// `Order::SetConditionValue`: set the value to base the skip on.
    pub(crate) fn set_condition_value(self, value: u16) {
        let mut dest = read_field!(self.0, dest);
        sb_u16(&mut dest, 0, 11, value);
        write_field!(self.0, dest, dest);
    }
    /// `Order::SetWaitTimetabled`: set if the wait time is explicitly timetabled (unless the
    /// order is conditional).
    pub(crate) fn set_wait_timetabled(self, timetabled: bool) {
        if !self.view().is_type(OrderType::OT_CONDITIONAL) {
            let mut flags = read_field!(self.0, flags);
            crate::bitmath_func::assign_bit8(&mut flags, 3, timetabled);
            write_field!(self.0, flags, flags);
        }
    }
    /// `Order::SetTravelTimetabled`: set if the travel time is explicitly timetabled (unless
    /// the order is conditional).
    pub(crate) fn set_travel_timetabled(self, timetabled: bool) {
        if !self.view().is_type(OrderType::OT_CONDITIONAL) {
            let mut flags = read_field!(self.0, flags);
            crate::bitmath_func::assign_bit8(&mut flags, 7, timetabled);
            write_field!(self.0, flags, flags);
        }
    }
    /// `Order::SetWaitTime`: set the time in ticks to wait at the destination.
    pub(crate) fn set_wait_time(self, time: u16) {
        write_field!(self.0, wait_time, time);
    }
    /// `Order::SetTravelTime`: set the time in ticks to take for travelling to the destination.
    pub(crate) fn set_travel_time(self, time: u16) {
        write_field!(self.0, travel_time, time);
    }
    /// `Order::SetMaxSpeed`: set the maxmimum speed in km-ish/h a vehicle is allowed to reach
    /// on the way to the destination.
    pub(crate) fn set_max_speed(self, speed: u16) {
        write_field!(self.0, max_speed, speed);
    }
    /// `Order::AssignOrder`: assign data to an order (from another order), member by member
    /// in the original's order.
    pub(crate) fn assign_order(self, other: OrderView<'_>) {
        let other = other.as_ptr();
        write_field!(self.0, r#type, read_field!(other, r#type));
        write_field!(self.0, flags, read_field!(other, flags));
        write_field!(self.0, dest, read_field!(other, dest));

        write_field!(self.0, refit_cargo, read_field!(other, refit_cargo));

        write_field!(self.0, wait_time, read_field!(other, wait_time));
        write_field!(self.0, travel_time, read_field!(other, travel_time));
        write_field!(self.0, max_speed, read_field!(other, max_speed));
    }
    /// The defaulted copy assignment `*this = other`.
    pub(crate) fn copy_assign(self, other: Order) {
        // SAFETY: The handle names a live, writable order; the store creates no reference.
        unsafe { self.0.write(other) };
    }
}

/// `Order::Free` on `v->current_order`: 'Free' the order.
pub(crate) fn free(v: VehicleRef) {
    current_order(v).free();
}
/// `Order::MakeDummy` on `v->current_order`: makes this order a Dummy order.
pub(crate) fn make_dummy(v: VehicleRef) {
    current_order(v).make_dummy();
}
/// `Order::MakeLeaveStation` on `v->current_order`: makes this order a Leave Station order.
pub(crate) fn make_leave_station(v: VehicleRef) {
    current_order(v).make_leave_station();
}

/// `v->current_order`, written in place.
#[expect(unsafe_code, reason = "wraps a live vehicle's current order pointer")]
pub(crate) fn current_order(v: VehicleRef) -> OrderRef {
    // SAFETY: Vehicle construction starts the order's lifetime before publication.
    unsafe { OrderRef::of(v.current_order_pointer()) }
}

/// The live orders of a list or backup, for the chunks that save, load and collect them.
#[derive(Clone, Copy)]
pub(crate) struct OrderVectorRef(*mut Vector);

impl OrderVectorRef {
    /// The live vector at `orders`.
    pub(crate) fn of(orders: *mut Vector) -> Self {
        Self(orders)
    }
    /// `size()`.
    #[expect(unsafe_code, reason = "field-sized read of a live order vector")]
    pub(crate) fn len(self) -> usize {
        read_field!(self.0, length)
    }
    /// The address of the order at `index`, for an index below [`Self::len`].
    #[expect(unsafe_code, reason = "reads a live order vector's storage pointer")]
    pub(crate) fn order_address(self, index: usize) -> *mut Order {
        read_field!(self.0, data).wrapping_add(index)
    }
    /// `emplace_back()`: the address of a new default order at the end, valid until the
    /// orders next change.
    #[expect(unsafe_code, reason = "grows a live order vector")]
    pub(crate) fn emplace_back(self) -> *mut Order {
        let index = self.len();
        // SAFETY: The live vector; no order handle is used across the growth.
        unsafe { (*self.0).resize(index + 1) };
        self.order_address(index)
    }
    /// `reserve(count)`.
    #[expect(unsafe_code, reason = "reserves a live order vector")]
    pub(crate) fn reserve(self, count: usize) {
        // SAFETY: The live vector; no order handle is used across the growth.
        unsafe { (*self.0).reserve_exact(count) };
    }
    /// `push_back(order)`.
    #[expect(unsafe_code, reason = "appends to a live order vector")]
    pub(crate) fn push_back(self, order: Order) {
        // SAFETY: The live vector; `order` is a copy outside it.
        unsafe { (*self.0).insert(self.len(), order) };
    }
}

/// A live `OrderList`'s record, read and written in place. A vehicle's list is resolved once
/// by an entry and again only after a call that can replace the vehicle's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct OrderListRef(*mut OrderList);

impl OrderListRef {
    /// The live list whose record is `list`.
    pub(crate) fn of(list: *mut OrderList) -> Self {
        Self(list)
    }
    /// The record.
    pub(crate) fn record(self) -> *mut OrderList {
        self.0
    }
    /// The native shell, for the C++ services that take a list.
    #[expect(unsafe_code, reason = "field-sized read of a live order list record")]
    pub(crate) fn shell(self) -> *mut NativeOrderList {
        read_field!(self.0, shell)
    }
    /// The list's orders, addressed in place.
    #[expect(unsafe_code, reason = "addresses a field of a live order list record")]
    fn vector(self) -> *mut Vector {
        // SAFETY: The live record; the address takes no reference.
        unsafe { &raw mut (*self.0).orders }
    }
    /// The list's orders, for the chunk.
    pub(crate) fn orders(self) -> OrderVectorRef {
        OrderVectorRef::of(self.vector())
    }
    /// The number of stored orders: `GetOrders().size()`, without the `VehicleOrderID`
    /// narrowing of `GetNumOrders`.
    #[expect(unsafe_code, reason = "field-sized read of a live order vector")]
    pub(crate) fn len(self) -> usize {
        read_field!(self.vector(), length)
    }
    /// `orders[index]` for an index below [`Self::len`], read and written in place.
    #[expect(unsafe_code, reason = "indexes a live order vector within length")]
    pub(crate) fn order(self, index: usize) -> OrderRef {
        // SAFETY: An index below the length names a live stored order of the span.
        unsafe { OrderRef::of(self.data().add(index)) }
    }
    /// The address of the stored orders, null while the vector has no capacity.
    #[expect(unsafe_code, reason = "reads a live order vector's storage pointer")]
    fn data(self) -> *mut Order {
        read_field!(self.vector(), data)
    }
    /// `old_order_index`.
    #[expect(unsafe_code, reason = "field-sized read of a live order list record")]
    pub(crate) fn old_order_index(self) -> u32 {
        read_field!(self.0, old_order_index)
    }
    /// `OrderList::GetFirstOrder`: get the first order of the order chain.
    pub(crate) fn get_first_order(self) -> VehicleOrderID {
        if self.len() == 0 {
            VehicleOrderID::INVALID_VEH_ORDER_ID
        } else {
            VehicleOrderID::from_base(0)
        }
    }
    /// `OrderList::GetOrderAt`: get a certain order of the order chain, `None` beyond its
    /// orders.
    pub(crate) fn get_order_at(self, index: VehicleOrderID) -> Option<OrderRef> {
        if index >= self.get_num_orders() {
            return None;
        }
        Some(self.order(usize::from(index.base())))
    }
    /// `OrderList::GetLastOrder`: get the last order of the order chain.
    pub(crate) fn get_last_order(self) -> VehicleOrderID {
        if self.len() == 0 {
            VehicleOrderID::INVALID_VEH_ORDER_ID
        } else {
            VehicleOrderID::from_base(self.get_num_orders().base().wrapping_sub(1))
        }
    }
    /// `OrderList::GetNext`: get the order after the given one or the first one, if the given
    /// one is the last one.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's static_cast"
    )]
    pub(crate) fn get_next(self, cur: VehicleOrderID) -> VehicleOrderID {
        if self.len() == 0 {
            return VehicleOrderID::INVALID_VEH_ORDER_ID;
        }
        // `(cur + 1) % GetNumOrders()` in `int`, narrowed to `VehicleOrderID`.
        VehicleOrderID::from_base(
            ((i32::from(cur.base()) + 1) % i32::from(self.get_num_orders().base())) as u8,
        )
    }
    /// `OrderList::GetNumOrders`: get number of orders in the order list.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's static_cast"
    )]
    pub(crate) fn get_num_orders(self) -> VehicleOrderID {
        // The original's static_cast of `std::size(orders)` to `VehicleOrderID`.
        VehicleOrderID::from_base(self.len() as u8)
    }
    /// `OrderList::GetNumManualOrders`: get number of manually added orders in the order list.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn get_num_manual_orders(self) -> VehicleOrderID {
        VehicleOrderID::from_base(read_field!(self.0, num_manual_orders))
    }
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn set_num_manual_orders(self, value: VehicleOrderID) {
        write_field!(self.0, num_manual_orders, value.base());
    }
    /// `OrderList::IsShared`: is this a shared order list?
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn is_shared(self) -> bool {
        read_field!(self.0, num_vehicles) > 1
    }
    /// `OrderList::GetFirstSharedVehicle`: get the first vehicle of this vehicle chain.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn get_first_shared_vehicle(self, s: &Leaves) -> Option<VehicleRef> {
        record_if(read_field!(self.0, first_shared), s)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn first_shared_shell(self) -> *mut OpenTTDVehicleShell {
        read_field!(self.0, first_shared)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn set_first_shared(self, v: *mut OpenTTDVehicleShell) {
        write_field!(self.0, first_shared, v);
    }
    /// `OrderList::GetNumVehicles`: return the number of vehicles that share this orders list.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn get_num_vehicles(self) -> u32 {
        read_field!(self.0, num_vehicles)
    }
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn set_num_vehicles(self, value: u32) {
        write_field!(self.0, num_vehicles, value);
    }
    /// `OrderList::AddVehicle`: adds the given vehicle to this shared order list. This is
    /// supposed to be called after the vehicle has been inserted into the shared vehicle chain.
    fn add_vehicle(self) {
        self.set_num_vehicles(self.get_num_vehicles().wrapping_add(1));
    }
    /// `OrderList::RemoveVehicle`: removes the vehicle from the shared order list. This is
    /// supposed to be called when the vehicle is still in the chain.
    #[expect(
        unsafe_code,
        reason = "field-sized access to live list and vehicle order owners"
    )]
    fn remove_vehicle(self, v: VehicleRef) {
        self.set_num_vehicles(self.get_num_vehicles().wrapping_sub(1));
        if v.shell() == self.first_shared_shell() {
            self.set_first_shared(read_field!(vehicle_orders(v), next_shared));
        }
    }
    /// `OrderList::GetTimetableTotalDuration`: gets the total duration of the vehicles
    /// timetable or `Ticks::INVALID_TICKS` is the timetable is not complete.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn get_timetable_total_duration(self) -> i32 {
        if self.is_complete_timetable() {
            read_field!(self.0, timetable_duration)
        } else {
            INVALID_TICKS
        }
    }
    /// `OrderList::GetTimetableDurationIncomplete`: gets the known duration of the vehicles
    /// timetable even if the timetable is not complete.
    #[expect(unsafe_code, reason = "field-sized access to a live order list record")]
    fn timetable_duration(self) -> i32 {
        read_field!(self.0, timetable_duration)
    }
    /// `list->index`: the list's pool index, which its shell holds.
    #[expect(unsafe_code, reason = "calls the native shell index leaf")]
    pub(crate) fn index(self, s: &Leaves) -> OrderListID {
        // SAFETY: The live list's shell.
        OrderListID::from_base(unsafe { (s.list_index)(self.shell()) })
    }
    /// `OrderList::GetTotalDuration`: gets the known duration of the vehicles orders,
    /// timetabled or not.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    pub(crate) fn get_total_duration(self) -> i32 {
        read_field!(self.0, total_duration)
    }
    /// `OrderList::UpdateTimetableDuration`: must be called if an order's timetable is changed
    /// to update internal book keeping.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn update_timetable_duration(self, delta: i32) {
        write_field!(
            self.0,
            timetable_duration,
            read_field!(self.0, timetable_duration).wrapping_add(delta)
        );
    }
    /// `OrderList::UpdateTotalDuration`: must be called if an order's timetable is changed to
    /// update internal book keeping.
    #[expect(unsafe_code, reason = "field-sized access to a live order list owner")]
    fn update_total_duration(self, delta: i32) {
        write_field!(
            self.0,
            total_duration,
            read_field!(self.0, total_duration).wrapping_add(delta)
        );
    }
}

/// `_order_backup_pool`: the pool with order backups, made at its first use and never freed,
/// as the original's static.
static ORDER_BACKUP_POOL: GameState<*mut PoolCore> = GameState::new(ptr::null_mut());

/// `OrderBackupPool`'s `Tgrowth_step`.
const ORDER_BACKUP_GROWTH_STEP: usize = 1;

/// The pool's `allocate`: a backup's bytes, not zeroed.
#[expect(unsafe_code, reason = "the pool's allocation leaf")]
unsafe extern "C" fn allocate_order_backup_bytes(_: *mut c_void, _: usize) -> *mut c_void {
    let layout = std::alloc::Layout::new::<OrderBackup>();
    // SAFETY: A backup's size is nonzero.
    let bytes = unsafe { std::alloc::alloc(layout) };
    if bytes.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    bytes.cast()
}

/// The pool's `deallocate`.
#[expect(unsafe_code, reason = "the pool's deallocation leaf")]
unsafe extern "C" fn deallocate_order_backup_bytes(_: *mut c_void, ob: *mut c_void, _: usize) {
    // SAFETY: The pool frees bytes `allocate_order_backup_bytes` returned.
    unsafe { std::alloc::dealloc(ob.cast(), std::alloc::Layout::new::<OrderBackup>()) };
}

/// The pool's `set_index`: a store to the new backup, whose other bytes are not yet written.
#[expect(unsafe_code, reason = "a field-sized store to the new backup")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
)]
unsafe extern "C" fn set_order_backup_index(_: *mut c_void, ob: *mut c_void, index: usize) {
    // SAFETY: `ob` is the pool's new allocation.
    unsafe {
        (&raw mut (*ob.cast::<OrderBackup>()).index).write(OrderBackupID::from_base(index as u8));
    }
}

/// The pool's `destroy`: `delete ob`, whose slot is the one its `index` names, or is searched
/// for where a loaded backup's `index` does not name it.
#[expect(unsafe_code, reason = "reads the live item and its pool")]
unsafe extern "C" fn destroy_order_backup(_: *mut c_void, ob: *mut c_void) {
    let ob = ob.cast::<OrderBackup>();
    let index = read_field!(ob, index);
    // SAFETY: The pool destroys a live item of its own.
    let slot = unsafe {
        if order_backups().shell(index) == ob {
            index.index()
        } else {
            order_backups()
                .iter()
                .find(|&(_, item, _)| item == ob)
                .map(|(slot, _, _)| slot)
                .expect("a live backup sits in a slot of the pool")
        }
    };
    OrderBackupRef { ob, slot }.delete();
}

/// The pool's `post_destructor`: `OrderBackup` has none.
extern "C" fn order_backup_post_destructor(_: *mut c_void, _: usize) {}

/// The order backup pool, made at its first use.
#[expect(unsafe_code, reason = "the process-wide pool's slot")]
fn order_backup_pool() -> *mut PoolCore {
    // SAFETY: The module's contract: the game-state mutex serializes the slot.
    unsafe {
        let slot = ORDER_BACKUP_POOL.get();
        if (*slot).is_null() {
            let config = PoolConfig {
                max_size: OrderBackupID::End.index(),
                growth_step: ORDER_BACKUP_GROWTH_STEP,
                cache: false,
                item_size: size_of::<OrderBackup>(),
                assertions: crate::services_assert::asserting(),
            };
            let ops = NativeOps {
                context: ptr::null_mut(),
                allocate: allocate_order_backup_bytes,
                deallocate: deallocate_order_backup_bytes,
                set_index: set_order_backup_index,
                destroy: destroy_order_backup,
                post_destructor: order_backup_post_destructor,
            };
            *slot = Box::into_raw(PoolCore::new(config, ops));
        }
        *slot
    }
}

/// The order backup pool's descriptor.
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn order_backup_pool_descriptor() -> *const PoolDescriptor {
    // SAFETY: The pool is never freed.
    unsafe { PoolCore::descriptor(order_backup_pool()) }
}

/// The typed view of the order backup pool.
#[expect(unsafe_code, reason = "a view of the process-wide pool")]
fn order_backups() -> TypedPool<OrderBackupID, OrderBackup, OrderBackup> {
    // SAFETY: The pool is never freed.
    unsafe { TypedPool::from_descriptor(order_backup_pool_descriptor()) }
}

/// `OrderBackup::CanAllocateItem()`.
#[expect(unsafe_code, reason = "the process-wide pool")]
fn order_backup_can_allocate_item() -> bool {
    // SAFETY: The module's contract: the game-state mutex serializes the pool.
    unsafe { PoolCore::can_allocate(order_backup_pool(), 1) }
}

/// `OrderBackup::Iterate()`: each live backup in ascending slot order, the pool's live extent
/// reread at each step, so that a body may delete the backup it visits.
#[expect(unsafe_code, reason = "iterates the live order backup pool")]
pub(crate) fn iterate_order_backups() -> impl Iterator<Item = OrderBackupRef> {
    // SAFETY: The pool is never freed; each step's reads end before the caller's body runs.
    unsafe { order_backups().iter() }.map(|(slot, _, ob)| OrderBackupRef { ob, slot })
}

/// `new (index) OrderBackup()`: a backup with the default members in slot `index`, for the
/// chunk that loads it. The pool's failures are returned for the caller to raise.
#[expect(unsafe_code, reason = "allocates and initialises a pool item")]
pub(crate) fn allocate_order_backup_at(
    index: OrderBackupID,
) -> Result<OrderBackupRef, AllocationError> {
    let pool = order_backup_pool();
    // SAFETY: The module's contract; the allocation is the pool's, of a backup's size, and
    // the record is written before it is bound.
    unsafe {
        let ob = PoolCore::allocate_at(pool, size_of::<OrderBackup>(), index.index())?;
        ob.cast::<OrderBackup>()
            .write(OrderBackup::new(OrderBackupID::Begin));
        PoolCore::bind_record(pool, index.index(), ob);
        Ok(OrderBackupRef {
            ob: ob.cast(),
            slot: index.index(),
        })
    }
}

/// `_order_backup_pool.CleanPool()`: delete every backup and reset the pool.
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn clean_order_backup_pool() {
    // SAFETY: The module's contract: the game-state mutex serializes the pool.
    unsafe { PoolCore::clean(order_backup_pool()) };
}

/// The orders of the live backup `ob`, for the codec, which passes the backup's address alone.
#[expect(unsafe_code, reason = "addresses a field of a live order backup")]
pub(crate) fn order_backup_orders(ob: *mut OrderBackup) -> OrderVectorRef {
    // SAFETY: The live backup; the address takes no reference.
    OrderVectorRef::of(unsafe { &raw mut (*ob).orders })
}

/// A live `OrderBackup`, read and written in place, and the pool slot it sits in.
#[derive(Clone, Copy)]
pub(crate) struct OrderBackupRef {
    ob: *mut OrderBackup,
    slot: usize,
}

impl OrderBackupRef {
    /// The backup's address, for the codec.
    pub(crate) fn as_ptr(self) -> *mut OrderBackup {
        self.ob
    }
    /// The backup's orders, for the chunk.
    pub(crate) fn orders(self) -> OrderVectorRef {
        OrderVectorRef::of(self.vector())
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live order backup")]
impl OrderBackupRef {
    /// `index`, which is not always the backup's slot ([`OrderBackup::index`]).
    pub(crate) fn index(self) -> OrderBackupID {
        read_field!(self.ob, index)
    }
    /// The `BaseConsist` members.
    fn consist(self) -> ConsistRef {
        // SAFETY: The live backup; the address takes no reference.
        ConsistRef(unsafe { &raw mut (*self.ob).consist })
    }
    /// `name`'s bytes, live until the name next changes.
    fn name(self) -> ByteSpan {
        // SAFETY: The live backup; the borrow ends with this read of its span.
        ByteSpan::of(unsafe { &(*self.ob).name })
    }
    /// `name.assign(value)`.
    fn set_name(self, value: &[u8]) {
        // SAFETY: The live backup, whose name nothing else borrows.
        let name = unsafe { &mut (*self.ob).name };
        name.clear();
        name.extend_from_slice(value);
    }
    /// `user`.
    fn user(self) -> u32 {
        read_field!(self.ob, user)
    }
    fn set_user(self, value: u32) {
        write_field!(self.ob, user, value);
    }
    /// `tile`.
    fn tile(self) -> TileIndex {
        read_field!(self.ob, tile)
    }
    fn set_tile(self, value: TileIndex) {
        write_field!(self.ob, tile, value);
    }
    /// `group`.
    fn group(self) -> GroupID {
        read_field!(self.ob, group)
    }
    fn set_group(self, value: GroupID) {
        write_field!(self.ob, group, value);
    }
    /// `clone`.
    fn clone_vehicle(self) -> Option<VehicleRef> {
        let clone = read_field!(self.ob, clone).cast_mut();
        (!clone.is_null()).then(|| VehicleRef::of(clone))
    }
    fn set_clone(self, value: Option<VehicleRef>) {
        let clone = value.map_or(ptr::null(), |v| v.0.as_ptr().cast_const());
        write_field!(self.ob, clone, clone);
    }
    /// The backup's orders, addressed in place.
    fn vector(self) -> *mut Vector {
        // SAFETY: The live backup; the address takes no reference.
        unsafe { &raw mut (*self.ob).orders }
    }
    /// `orders[index]` for an index below the orders' length.
    fn order(self, index: usize) -> OrderView<'static> {
        // SAFETY: An index below the length names a live stored order.
        unsafe { OrderView::of(self.orders().order_address(index)) }
    }
    /// `old_order_index`.
    pub(crate) fn old_order_index(self) -> u32 {
        read_field!(self.ob, old_order_index)
    }
    /// `delete this`: the backup's name and orders, then its slot. The backup is dead
    /// afterwards.
    pub(crate) fn delete(self) {
        let pool = order_backup_pool();
        let index = self.index();
        // SAFETY: The module's contract: the game-state mutex serializes the pool, whose live
        // item this is; it is unbound before it is dropped, and freed last.
        unsafe {
            PoolCore::retire_record(pool, self.slot);
            ptr::drop_in_place(self.ob);
            // `PoolItem::operator delete` frees the slot the item's `index` names, which it
            // asserts is this item's. Past a disabled assertion that is undefined where a loaded
            // backup sits in another slot (#1322); the slot freed here is the backup's own.
            native_assert!(order_backups().shell(index) == self.ob);
            PoolCore::free_item(pool, size_of::<OrderBackup>(), self.slot);
        }
    }
}

/// `BaseStation::GetIfValid(index)`, null where invalid.
#[expect(unsafe_code, reason = "reads the process-lifetime station table")]
fn base_station_get_if_valid(index: StationID, s: &Leaves) -> *mut crate::station::BaseStation {
    // SAFETY: The station command table names the process-lifetime station table.
    let station = unsafe { &*s.station_commands().station };
    (station.get)(index.base())
}

/// `BaseStation::owner` of a station a lookup returned.
#[expect(unsafe_code, reason = "reads the process-lifetime station table")]
fn base_station_owner(st: *mut crate::station::BaseStation, s: &Leaves) -> Owner {
    // SAFETY: The station command table names the process-lifetime station table.
    let station = unsafe { &*s.station_commands().station };
    CompanyID::from_base((station.station_owner)(st))
}

/// `new OrderList()` followed by the constructor's body: `orders` in place and
/// `Initialize(v)`.
fn new_order_list(v: VehicleRef, orders: impl FnOnce(OrderListRef), s: &Leaves) -> OrderListRef {
    let list = OrderListRef::of((s.allocate_list)());
    orders(list);
    list.initialize(v, s);
    list
}

impl OrderListRef {
    /// `OrderList::Initialize`: recomputes everything. `v` is one of vehicle that is using
    /// this orderlist.
    #[expect(unsafe_code, reason = "field-sized write to a live order list owner")]
    pub(crate) fn initialize(self, v: VehicleRef, s: &Leaves) {
        self.set_first_shared(v.shell());

        self.set_num_manual_orders(VehicleOrderID::from_base(0));
        self.set_num_vehicles(1);
        write_field!(self.0, timetable_duration, 0);

        for index in 0..self.len() {
            let o = self.order(index).view();
            if !o.is_type(OrderType::OT_IMPLICIT) {
                self.set_num_manual_orders(VehicleOrderID::from_base(
                    self.get_num_manual_orders().base().wrapping_add(1),
                ));
            }
            self.update_total_duration(i32::from(o.wait_time()) + i32::from(o.travel_time()));
        }

        self.recalculate_timetable_duration();

        let mut u = previous_shared(record(self.first_shared_shell(), s), s);
        while let Some(shared) = u {
            self.set_num_vehicles(self.get_num_vehicles().wrapping_add(1));
            self.set_first_shared(shared.shell());
            u = previous_shared(shared, s);
        }

        let mut u = next_shared(v, s);
        while let Some(shared) = u {
            self.set_num_vehicles(self.get_num_vehicles().wrapping_add(1));
            u = next_shared(shared, s);
        }
    }

    /// `OrderList::RecalculateTimetableDuration`: recomputes timetable duration. Split out
    /// into a separate function so it can be used by afterload.
    #[expect(unsafe_code, reason = "field-sized write to a live order list owner")]
    pub(crate) fn recalculate_timetable_duration(self) {
        write_field!(self.0, timetable_duration, 0);
        for index in 0..self.len() {
            let o = self.order(index).view();
            self.update_timetable_duration(
                i32::from(o.timetabled_wait()) + i32::from(o.timetabled_travel()),
            );
        }
    }

    /// `OrderList::FreeChain`: free a complete order chain. If `keep_orderlist` is true only
    /// delete the orders, otherwise also delete the `OrderList`. Do not use on
    /// `current_order` vehicle orders!
    #[expect(
        unsafe_code,
        reason = "clears or deletes a live order list shell and owner"
    )]
    pub(crate) fn free_chain(self, keep_orderlist: bool, s: &Leaves) {
        /* We can visit oil rigs and buoys that are not our own. They will be shown in
         * the list of stations. So, we need to invalidate that window if needed. */
        for index in 0..self.len() {
            let order = self.order(index).view();
            if order.is_type(OrderType::OT_GOTO_STATION)
                || order.is_type(OrderType::OT_GOTO_WAYPOINT)
            {
                let bs = base_station_get_if_valid(order.get_destination().to_station_id(), s);
                if !bs.is_null() && base_station_owner(bs, s) == Owner::OWNER_NONE {
                    invalidate_window_classes_data(WindowClass::WC_STATION_LIST, 0, false);
                    break;
                }
            }
        }

        if keep_orderlist {
            // SAFETY: The live vector; no order handle is used across the clear.
            unsafe { (*self.vector()).resize(0) };
            self.set_num_manual_orders(VehicleOrderID::from_base(0));
            write_field!(self.0, timetable_duration, 0);
        } else {
            // SAFETY: The live shell, whose record no handle uses after this call.
            unsafe { (s.delete_list)(self.shell()) };
        }
    }

    /// `OrderList::GetNextDecisionNode`: get the next order which will make the given vehicle
    /// stop at a station or refit at a depot or evaluate a non-trivial condition. `next` is
    /// the order to start looking at, `hops` the number of orders we have already looked at.
    /// Returns either of a station order, a refitting depot order, a non-trivial conditional
    /// order or `INVALID_VEH_ORDER_ID` if the vehicle won't stop anymore.
    pub(crate) fn get_next_decision_node(self, next: VehicleOrderID, hops: u32) -> VehicleOrderID {
        if hops > u32::from(self.get_num_orders().base()) || next >= self.get_num_orders() {
            return VehicleOrderID::INVALID_VEH_ORDER_ID;
        }

        let order_next = self.order(usize::from(next.base())).view();
        if order_next.is_type(OrderType::OT_CONDITIONAL) {
            if order_next.condition_variable() != OrderConditionVariable::Unconditionally {
                return next;
            }

            /* We can evaluate trivial conditions right away. They're conceptually
             * the same as regular order progression. */
            return self.get_next_decision_node(
                order_next.condition_skip_to_order(),
                hops.wrapping_add(1),
            );
        }

        if order_next.is_type(OrderType::OT_GOTO_DEPOT) {
            if order_next
                .get_depot_action_type()
                .test(OrderDepotActionFlag::Halt)
            {
                return VehicleOrderID::INVALID_VEH_ORDER_ID;
            }
            if order_next.is_refit() {
                return next;
            }
        }

        if !order_next.can_load_or_unload() {
            return self.get_next_decision_node(self.get_next(next), hops.wrapping_add(1));
        }

        next
    }

    /// `OrderList::GetNextStoppingStation`: recursively determine the next deterministic
    /// station to stop at, passing each to `next_station` in the order the original appends
    /// them. `first` is the order to start searching at or `INVALID_VEH_ORDER_ID` to start at
    /// `cur_implicit_order_index + 1`; `hops` the number of orders we have already looked at.
    /// The vehicle is currently loading and `v->last_station_visited` is meaningful.
    pub(crate) fn get_next_stopping_station(
        self,
        next_station: &mut impl FnMut(StationID),
        v: VehicleRef,
        first: VehicleOrderID,
        mut hops: u32,
    ) {
        let mut next = first;
        if first == VehicleOrderID::INVALID_VEH_ORDER_ID {
            next = consist(v).cur_implicit_order_index();
            if next >= self.get_num_orders() {
                next = self.get_first_order();
                if next == VehicleOrderID::INVALID_VEH_ORDER_ID {
                    return;
                }
            } else {
                /* GetNext never returns INVALID_VEH_ORDER_ID if there is a valid station in the list.
                 * As the given "next" is already valid and a station in the list, we
                 * don't have to check for INVALID_VEH_ORDER_ID here. */
                next = self.get_next(next);
                native_assert!(next != VehicleOrderID::INVALID_VEH_ORDER_ID);
            }
        }

        let orders = |index: VehicleOrderID| self.order(usize::from(index.base())).view();
        loop {
            hops = hops.wrapping_add(1);
            next = self.get_next_decision_node(next, hops);

            /* Resolve possibly nested conditionals by estimation. */
            while next != VehicleOrderID::INVALID_VEH_ORDER_ID
                && orders(next).is_type(OrderType::OT_CONDITIONAL)
            {
                /* We return both options of conditional orders. */
                let skip_to =
                    self.get_next_decision_node(orders(next).condition_skip_to_order(), hops);
                let advance = self.get_next_decision_node(self.get_next(next), hops);
                if advance == VehicleOrderID::INVALID_VEH_ORDER_ID
                    || advance == first
                    || skip_to == advance
                {
                    next = if skip_to == first {
                        VehicleOrderID::INVALID_VEH_ORDER_ID
                    } else {
                        skip_to
                    };
                } else if skip_to == VehicleOrderID::INVALID_VEH_ORDER_ID || skip_to == first {
                    next = if advance == first {
                        VehicleOrderID::INVALID_VEH_ORDER_ID
                    } else {
                        advance
                    };
                } else {
                    self.get_next_stopping_station(next_station, v, skip_to, hops);
                    self.get_next_stopping_station(next_station, v, advance, hops);
                    return;
                }
                hops = hops.wrapping_add(1);
            }

            /* Don't return a next stop if the vehicle has to unload everything. */
            if next == VehicleOrderID::INVALID_VEH_ORDER_ID
                || ((orders(next).is_type(OrderType::OT_GOTO_STATION)
                    || orders(next).is_type(OrderType::OT_IMPLICIT))
                    && orders(next).get_destination().to_station_id() == v.last_station_visited()
                    && (orders(next).unload_type() == OrderUnloadType::Transfer
                        || orders(next).unload_type() == OrderUnloadType::Unload))
            {
                return;
            }
            if !(orders(next).is_type(OrderType::OT_GOTO_DEPOT)
                || orders(next).get_destination().to_station_id() == v.last_station_visited())
            {
                break;
            }
        }

        next_station(orders(next).get_destination().to_station_id());
    }

    /// `OrderList::InsertOrderAt`: insert a new order into the order chain. `index` is the
    /// position where the order is supposed to be inserted.
    #[expect(unsafe_code, reason = "inserts into a live order vector")]
    pub(crate) fn insert_order_at(self, order: Order, index: VehicleOrderID, s: &Leaves) {
        let index = usize::from(index.base()).min(self.len());
        // SAFETY: The live vector; no order handle is used across the insertion.
        unsafe { (*self.vector()).insert(index, order) };
        let new_order = self.order(index).view();

        if !new_order.is_type(OrderType::OT_IMPLICIT) {
            self.set_num_manual_orders(VehicleOrderID::from_base(
                self.get_num_manual_orders().base().wrapping_add(1),
            ));
        }
        self.update_timetable_duration(
            i32::from(new_order.timetabled_wait()) + i32::from(new_order.timetabled_travel()),
        );
        self.update_total_duration(
            i32::from(new_order.wait_time()) + i32::from(new_order.travel_time()),
        );

        /* We can visit oil rigs and buoys that are not our own. They will be shown in
         * the list of stations. So, we need to invalidate that window if needed. */
        if new_order.is_type(OrderType::OT_GOTO_STATION)
            || new_order.is_type(OrderType::OT_GOTO_WAYPOINT)
        {
            let bs = (s.shared().base_station)(new_order.get_destination().to_station_id().base());
            if base_station_owner(bs, s) == Owner::OWNER_NONE {
                invalidate_window_classes_data(WindowClass::WC_STATION_LIST, 0, false);
            }
        }
    }

    /// `OrderList::DeleteOrderAt`: remove an order from the order list and delete it. `index`
    /// is the position of the order which is to be deleted.
    #[expect(unsafe_code, reason = "erases from a live order vector")]
    pub(crate) fn delete_order_at(self, index: VehicleOrderID) {
        let index = usize::from(index.base());
        if index >= self.len() {
            return;
        }
        let to_remove = self.order(index).view();

        if !to_remove.is_type(OrderType::OT_IMPLICIT) {
            self.set_num_manual_orders(VehicleOrderID::from_base(
                self.get_num_manual_orders().base().wrapping_sub(1),
            ));
        }

        self.update_timetable_duration(
            -(i32::from(to_remove.timetabled_wait()) + i32::from(to_remove.timetabled_travel())),
        );
        self.update_total_duration(
            -(i32::from(to_remove.wait_time()) + i32::from(to_remove.travel_time())),
        );

        // SAFETY: The live vector; `to_remove` is not used after the erasure.
        unsafe { (*self.vector()).erase(index) };
    }

    /// `OrderList::MoveOrder`: move an order to another position within the order list.
    /// `from` is the zero-based position of the order to move, `to` the zero-based position
    /// where the order is moved to.
    #[expect(unsafe_code, reason = "rotates orders in a live order vector")]
    pub(crate) fn move_order(self, from: VehicleOrderID, to: VehicleOrderID) {
        if from == to {
            return;
        }
        if from >= self.get_num_orders() {
            return;
        }
        if to >= self.get_num_orders() {
            return;
        }

        // SAFETY: The live vector; both positions are below its length.
        unsafe { (*self.vector()).rotate(usize::from(from.base()), usize::from(to.base())) };
    }

    /// `OrderList::IsCompleteTimetable`: checks whether all orders of the list have a filled
    /// timetable.
    pub(crate) fn is_complete_timetable(self) -> bool {
        for index in 0..self.len() {
            let o = self.order(index).view();
            /* Implicit orders are, by definition, not timetabled. */
            if o.is_type(OrderType::OT_IMPLICIT) {
                continue;
            }
            if !o.is_completely_timetabled() {
                return false;
            }
        }
        true
    }

    /// `OrderList::DebugCheckSanity`: checks for internal consistency of order list. Triggers
    /// assertion if something is wrong. The original compiles it, and its one call, only
    /// under `WITH_ASSERT`.
    fn debug_check_sanity(self, s: &Leaves) {
        let mut check_num_orders = VehicleOrderID::from_base(0);
        let mut check_num_manual_orders = VehicleOrderID::from_base(0);
        let mut check_num_vehicles: u32 = 0;
        let mut check_timetable_duration: i32 = 0;
        let mut check_total_duration: i32 = 0;

        crate::debug::debug!(
            misc,
            6,
            "Checking OrderList {} for sanity...",
            self.index(s).base()
        );

        for index in 0..self.len() {
            let o = self.order(index).view();
            check_num_orders = VehicleOrderID::from_base(check_num_orders.base().wrapping_add(1));
            if !o.is_type(OrderType::OT_IMPLICIT) {
                check_num_manual_orders =
                    VehicleOrderID::from_base(check_num_manual_orders.base().wrapping_add(1));
            }
            check_timetable_duration = check_timetable_duration
                .wrapping_add(i32::from(o.timetabled_wait()) + i32::from(o.timetabled_travel()));
            check_total_duration = check_total_duration
                .wrapping_add(i32::from(o.wait_time()) + i32::from(o.travel_time()));
        }
        native_assert!(self.get_num_orders() == check_num_orders);
        native_assert!(self.get_num_manual_orders() == check_num_manual_orders);
        native_assert!(self.timetable_duration() == check_timetable_duration);
        native_assert!(self.get_total_duration() == check_total_duration);

        let mut v = self.get_first_shared_vehicle(s);
        while let Some(u) = v {
            check_num_vehicles = check_num_vehicles.wrapping_add(1);
            native_assert!(crate::vehicle_base::orders(u.0.as_ptr()) == self.0);
            v = next_shared(u, s);
        }
        native_assert!(self.get_num_vehicles() == check_num_vehicles);
        crate::debug::debug!(
            misc,
            6,
            "... detected {} orders ({} manual), {} vehicles, {} timetabled, {} total",
            u32::from(self.get_num_orders().base()),
            u32::from(self.get_num_manual_orders().base()),
            self.get_num_vehicles(),
            self.timetable_duration(),
            self.get_total_duration()
        );
    }
}

/// `Vehicle::orders`: the vehicle's order list, `None` where it has none.
pub(crate) fn order_list(v: VehicleRef) -> Option<OrderListRef> {
    let list = crate::vehicle_base::orders(v.0.as_ptr());
    (!list.is_null()).then(|| OrderListRef::of(list))
}

/// `OrderList::Iterate()`: each live list in ascending pool order, the pool's live extent
/// reread at each step.
#[expect(unsafe_code, reason = "iterates the live order list pool")]
pub(crate) fn iterate_lists(s: &Leaves) -> impl Iterator<Item = OrderListRef> {
    // SAFETY: The table's process-lifetime pool descriptor; each step's reads end before the
    // caller's body runs.
    unsafe { s.pool().iter() }.map(|(_, _, record)| OrderListRef::of(record))
}

/// `GetNumOrders()` of a vehicle whose resolved list is `list`: 0 without one.
fn num_orders(list: Option<OrderListRef>) -> VehicleOrderID {
    list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders)
}

/// `GetNumManualOrders()` of a vehicle whose resolved list is `list`: 0 without one.
fn num_manual_orders(list: Option<OrderListRef>) -> VehicleOrderID {
    list.map_or(
        VehicleOrderID::from_base(0),
        OrderListRef::get_num_manual_orders,
    )
}

/// `GetOrder(index)` of a vehicle whose resolved list is `list`.
fn order_in(list: Option<OrderListRef>, index: VehicleOrderID) -> Option<OrderRef> {
    list?.get_order_at(index)
}

/// `GetFirstOrder()` of a vehicle whose resolved list is `list`.
fn first_order_in(list: Option<OrderListRef>) -> Option<OrderRef> {
    let list = list?;
    list.get_order_at(list.get_first_order())
}

/// `GetLastOrder()` of a vehicle whose resolved list is `list`.
fn last_order_in(list: Option<OrderListRef>) -> Option<OrderRef> {
    let list = list?;
    list.get_order_at(list.get_last_order())
}

/// `FirstShared()` of the vehicle `v` whose resolved list is `list`. With no list the
/// original returns the stored `first` link as it is, null included.
fn first_shared_in(list: Option<OrderListRef>, v: VehicleRef, s: &Leaves) -> Option<VehicleRef> {
    match list {
        None => v.first_link(),
        Some(list) => list.get_first_shared_vehicle(s),
    }
}

/// `v->orders` of the resolved list `list`, dereferenced unchecked where the original reads
/// it without a test.
fn deref_list(list: Option<OrderListRef>, v: VehicleRef) -> OrderListRef {
    list.unwrap_or_else(|| list_of(v))
}

/// `v->GetOrder(index)`, dereferenced unchecked where the original reads the order without a
/// test: the stored order `index` of the vehicle's list.
pub(crate) fn get_order_unchecked(v: VehicleRef, index: VehicleOrderID) -> OrderRef {
    list_of(v).order(usize::from(index.base()))
}

/// `v->orders`, dereferenced unchecked where the original reads it without a test.
fn list_of(v: VehicleRef) -> OrderListRef {
    OrderListRef::of(crate::vehicle_base::orders(v.0.as_ptr()))
}

/// `v->PreviousShared()`, dereferenced unchecked where the original reads it without a test.
#[expect(
    unsafe_code,
    reason = "field-sized read of a vehicle's shared-order link"
)]
fn previous_shared_of(v: VehicleRef, s: &Leaves) -> VehicleRef {
    record(read_field!(vehicle_orders(v), previous_shared), s)
}

/// `v->orders = list`.
#[expect(
    unsafe_code,
    reason = "field-sized write of a vehicle's order list pointer"
)]
fn set_order_list(v: VehicleRef, list: Option<OrderListRef>) {
    write_field!(
        vehicle_orders(v),
        orders,
        list.map_or(ptr::null_mut(), OrderListRef::record)
    );
}

/// `Vehicle::NextShared`: get the next vehicle of the shared vehicle chain.
#[expect(
    unsafe_code,
    reason = "field-sized read of a vehicle's shared-order link"
)]
pub(crate) fn next_shared(v: VehicleRef, s: &Leaves) -> Option<VehicleRef> {
    record_if(read_field!(vehicle_orders(v), next_shared), s)
}

/// `Vehicle::PreviousShared`: get the previous vehicle of the shared vehicle chain.
#[expect(
    unsafe_code,
    reason = "field-sized read of a vehicle's shared-order link"
)]
pub(crate) fn previous_shared(v: VehicleRef, s: &Leaves) -> Option<VehicleRef> {
    record_if(read_field!(vehicle_orders(v), previous_shared), s)
}

/// `Vehicle::FirstShared`: get the first vehicle of this vehicle chain.
pub(crate) fn first_shared(v: VehicleRef, s: &Leaves) -> Option<VehicleRef> {
    first_shared_in(order_list(v), v, s)
}

/// `Vehicle::GetNumOrders`: get the number of orders this vehicle has.
pub(crate) fn get_num_orders(v: VehicleRef) -> VehicleOrderID {
    num_orders(order_list(v))
}

/// `Vehicle::GetOrder`: returns order `index` of a vehicle or `None` when it doesn't exists.
pub(crate) fn get_order(v: VehicleRef, index: VehicleOrderID) -> Option<OrderRef> {
    order_list(v)?.get_order_at(index)
}

/// `Vehicle::Orders`: the vehicle's orders, `None` for an empty span.
pub(crate) fn orders(v: VehicleRef) -> Option<OrderListRef> {
    order_list(v)
}

/// `std::ranges::any_of(v->Orders(), predicate)`.
fn any_order(v: VehicleRef, predicate: impl Fn(OrderView<'_>) -> bool) -> bool {
    any_order_in(order_list(v), predicate)
}

/// `std::ranges::any_of(v->Orders(), predicate)` over the vehicle's resolved list `list`.
fn any_order_in(list: Option<OrderListRef>, predicate: impl Fn(OrderView<'_>) -> bool) -> bool {
    list.is_some_and(|list| (0..list.len()).any(|index| predicate(list.order(index).view())))
}

/// `Vehicle::GetNextStoppingStation`: get the next station the vehicle will stop at, passing
/// each to `next_station`.
pub(crate) fn get_next_stopping_station(v: VehicleRef, next_station: &mut impl FnMut(StationID)) {
    let Some(list) = order_list(v) else {
        return;
    };
    list.get_next_stopping_station(next_station, v, VehicleOrderID::INVALID_VEH_ORDER_ID, 0);
}

/// `Vehicle::IsGroundVehicle`: check if the vehicle is a ground vehicle.
fn is_ground_vehicle(v: VehicleRef) -> bool {
    crate::vehicle_base::is_ground_vehicle(v.r#type())
}

/// `SetBit` or `ClrBit` of `GVF_SUPPRESS_IMPLICIT_ORDERS` in `v->GetGroundVehicleFlags()`.
fn assign_suppress_implicit_orders(v: VehicleRef, suppress: bool) {
    let mut gv_flags = v.get_ground_vehicle_flags();
    assign_bit16(
        &mut gv_flags,
        GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying(),
        suppress,
    );
    v.set_ground_vehicle_flags(gv_flags);
}

/// `Vehicle::SkipToNextRealOrderIndex`: advance `cur_real_order_index` to the next real
/// order. `cur_implicit_order_index` is not touched.
/// `list` is the vehicle's `orders`, resolved by the caller.
fn skip_to_next_real_order_index(v: VehicleRef, list: Option<OrderListRef>) {
    let c = consist(v);
    if num_manual_orders(list).base() > 0 {
        let list = deref_list(list, v);
        /* Advance to next real order */
        loop {
            c.set_cur_real_order_index(VehicleOrderID::from_base(
                c.cur_real_order_index().base().wrapping_add(1),
            ));
            if c.cur_real_order_index() >= list.get_num_orders() {
                c.set_cur_real_order_index(VehicleOrderID::from_base(0));
            }
            if !list
                .order(usize::from(c.cur_real_order_index().base()))
                .view()
                .is_type(OrderType::OT_IMPLICIT)
            {
                break;
            }
        }
    } else {
        c.set_cur_real_order_index(VehicleOrderID::from_base(0));
    }
}

/// `Vehicle::IncrementImplicitOrderIndex`: increments `cur_implicit_order_index`, keeps care
/// of the wrap-around and invalidates the GUI. `cur_real_order_index` is incremented as well,
/// if needed. Note: `current_order` is not invalidated.
pub(crate) fn increment_implicit_order_index(v: VehicleRef, s: &Leaves) {
    let c = consist(v);
    // `this->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);
    if c.cur_implicit_order_index() == c.cur_real_order_index() {
        /* Increment real order index as well */
        skip_to_next_real_order_index(v, list);
    }

    native_assert!(
        c.cur_real_order_index().base() == 0 || c.cur_real_order_index() < num_orders(list)
    );

    /* Advance to next implicit order */
    loop {
        c.set_cur_implicit_order_index(VehicleOrderID::from_base(
            c.cur_implicit_order_index().base().wrapping_add(1),
        ));
        if c.cur_implicit_order_index() >= num_orders(list) {
            c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
        }
        if c.cur_implicit_order_index() == c.cur_real_order_index()
            || deref_list(list, v)
                .order(usize::from(c.cur_implicit_order_index().base()))
                .view()
                .is_type(OrderType::OT_IMPLICIT)
        {
            break;
        }
    }

    invalidate_vehicle_order(v, 0, s);
}

/// `Vehicle::IncrementRealOrderIndex`: advanced `cur_real_order_index` to the next real order,
/// keeps care of the wrap-around and invalidates the GUI. `cur_implicit_order_index` is
/// incremented as well, if it was equal to `cur_real_order_index`, i.e.
/// `cur_real_order_index` is skipped but not any implicit orders. Note: `current_order` is not
/// invalidated.
pub(crate) fn increment_real_order_index(v: VehicleRef, s: &Leaves) {
    let c = consist(v);
    if c.cur_implicit_order_index() == c.cur_real_order_index() {
        /* Increment both real and implicit order */
        increment_implicit_order_index(v, s);
    } else {
        /* Increment real order only */
        skip_to_next_real_order_index(v, order_list(v));
        invalidate_vehicle_order(v, 0, s);
    }
}

/// `Vehicle::UpdateRealOrderIndex`: skip implicit orders until `cur_real_order_index` is a
/// non-implicit order.
pub(crate) fn update_real_order_index(v: VehicleRef) {
    update_real_order_index_in(v, order_list(v));
}

/// `Vehicle::UpdateRealOrderIndex` over the vehicle's `orders` `list`, resolved by the caller:
/// nothing below replaces it.
fn update_real_order_index_in(v: VehicleRef, list: Option<OrderListRef>) {
    let c = consist(v);
    let num_orders = list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders);
    /* Make sure the index is valid */
    if c.cur_real_order_index() >= num_orders {
        c.set_cur_real_order_index(VehicleOrderID::from_base(0));
    }

    if let Some(list) = list.filter(|list| list.get_num_manual_orders().base() > 0) {
        /* Advance to next real order */
        while list
            .order(usize::from(c.cur_real_order_index().base()))
            .view()
            .is_type(OrderType::OT_IMPLICIT)
        {
            c.set_cur_real_order_index(VehicleOrderID::from_base(
                c.cur_real_order_index().base().wrapping_add(1),
            ));
            if c.cur_real_order_index() >= num_orders {
                c.set_cur_real_order_index(VehicleOrderID::from_base(0));
            }
        }
    } else {
        c.set_cur_real_order_index(VehicleOrderID::from_base(0));
    }
}

/// `InvalidateVehicleOrder(v, data)`: updates the widgets of a vehicle which contains the
/// order-data.
#[expect(unsafe_code, reason = "calls the native window invalidation hook")]
fn invalidate_vehicle_order(v: VehicleRef, data: i32, s: &Leaves) {
    // SAFETY: The live vehicle shell; the C++ body reads only its index.
    unsafe { (s.invalidate_vehicle_order)(v.shell(), data) };
}

/// `Vehicle::HasDepotOrder`: checks if a vehicle has a depot in its order list. True iff at
/// least one order is a depot order.
pub(crate) fn has_depot_order(v: VehicleRef) -> bool {
    any_order(v, |order| order.is_type(OrderType::OT_GOTO_DEPOT))
}

/// `Vehicle::HasFullLoadOrder`: check if the current vehicle has a full load order. `list`
/// is the vehicle's `orders`, resolved by the caller.
fn has_full_load_order(list: Option<OrderListRef>) -> bool {
    any_order_in(list, |o| {
        o.is_type(OrderType::OT_GOTO_STATION) && o.is_full_load()
    })
}

/// `Vehicle::HasConditionalOrder`: check if the current vehicle has a conditional order.
/// `list` is the vehicle's `orders`, resolved by the caller.
fn has_conditional_order(list: Option<OrderListRef>) -> bool {
    any_order_in(list, |o| o.is_type(OrderType::OT_CONDITIONAL))
}

/// `Vehicle::HasUnbunchingOrder`: check if the current vehicle has an unbunching order.
/// `list` is the vehicle's `orders`, resolved by the caller.
fn has_unbunching_order(list: Option<OrderListRef>) -> bool {
    any_order_in(list, |o| {
        o.is_type(OrderType::OT_GOTO_DEPOT)
            && o.get_depot_action_type()
                .test(OrderDepotActionFlag::Unbunch)
    })
}

/// `PreviousOrderIsUnbunching`: check if the previous order is a depot unbunching order.
/// `list` is the vehicle's `orders`, resolved by the caller.
fn previous_order_is_unbunching(v: VehicleRef, list: Option<OrderListRef>) -> bool {
    let c = consist(v);
    /* If we are headed for the first order, we must wrap around back to the last order. */
    let is_first_order = order_in(list, c.cur_implicit_order_index()).map(|o| o.view().as_ptr())
        == first_order_in(list).map(|o| o.view().as_ptr());
    let previous_order = if is_first_order {
        last_order_in(list)
    } else {
        order_in(
            list,
            VehicleOrderID::from_base(c.cur_implicit_order_index().base().wrapping_sub(1)),
        )
    };

    let Some(previous_order) = previous_order.map(OrderRef::view) else {
        return false;
    };
    if !previous_order.is_type(OrderType::OT_GOTO_DEPOT) {
        return false;
    }
    previous_order
        .get_depot_action_type()
        .test(OrderDepotActionFlag::Unbunch)
}

/// `Vehicle::LeaveUnbunchingDepot`: leave an unbunching depot and calculate the next departure
/// time for shared order vehicles.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original's conversion to `TickCounter`"
)]
pub(crate) fn leave_unbunching_depot(v: VehicleRef, s: &Leaves) {
    // `this->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);
    /* Don't do anything if this is not our unbunching order. */
    if !previous_order_is_unbunching(v, list) {
        return;
    }

    let c = consist(v);
    let counter = (s.shared().tick_counter)();
    /* Set the start point for this round trip time. */
    c.set_depot_unbunching_last_departure(counter);

    /* Tell the timetable we are now "on time." */
    c.set_lateness_counter(0);
    set_window_dirty(
        WindowClass::WC_VEHICLE_TIMETABLE,
        WindowNumber::from(v.index(s.newgrf())),
    );

    /* Find the average travel time of vehicles that we share orders with. */
    let mut num_vehicles = 0i32;
    let mut total_travel_time = 0i32;

    let mut u = first_shared_in(list, v, s);
    while let Some(shared) = u {
        u = next_shared(shared, s);
        /* Ignore vehicles that are manually stopped or crashed. */
        if shared.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) {
            continue;
        }

        num_vehicles = num_vehicles.wrapping_add(1);
        total_travel_time = total_travel_time.wrapping_add(consist(shared).round_trip_time());
    }

    /* Make sure we cannot divide by 0. */
    num_vehicles = num_vehicles.max(1);

    /* Calculate the separation by finding the average travel time, then calculating equal separation (minimum 1 tick) between vehicles. */
    let separation = (total_travel_time / num_vehicles / num_vehicles).max(1);
    // `TickCounter + Ticks`: the `int32_t` separation converts to `uint64_t`.
    let next_departure = (s.shared().tick_counter)().wrapping_add(separation as u64);

    /* Set the departure time of all vehicles that we share orders with. */
    let mut u = first_shared_in(list, v, s);
    while let Some(shared) = u {
        u = next_shared(shared, s);
        /* Ignore vehicles that are manually stopped or crashed. */
        if shared.vehstatus().any(
            VehStates::from_element(VehState::Stopped)
                .with(VehStates::from_element(VehState::Crashed)),
        ) {
            continue;
        }

        consist(shared).set_depot_unbunching_next_departure(next_departure);
        set_window_dirty(
            WindowClass::WC_VEHICLE_VIEW,
            WindowNumber::from(shared.index(s.newgrf())),
        );
    }
}

/// `Vehicle::IsWaitingForUnbunching` after its `assert(this->IsInDepot())`, which
/// `vehicle::is_waiting_for_unbunching` makes: check whether a vehicle inside a depot is
/// waiting for unbunching. True if the vehicle must continue waiting, or false if it may try
/// to leave the depot.
pub(crate) fn is_waiting_for_unbunching(v: VehicleRef, s: &Leaves) -> bool {
    // `this->orders` is resolved once for the two tests and `PreviousOrderIsUnbunching`.
    let list = order_list(v);
    /* Don't bother if there are no vehicles sharing orders. */
    if !list.is_some_and(OrderListRef::is_shared) {
        return false;
    }

    /* Don't do anything if there aren't enough orders. */
    if num_orders(list).base() <= 1 {
        return false;
    }

    /* Don't do anything if this is not our unbunching order. */
    if !previous_order_is_unbunching(v, list) {
        return false;
    }

    consist(v).depot_unbunching_next_departure() > (s.shared().tick_counter)()
}

/// The unbunching round-trip measurement of `VehicleEnterDepot`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `Ticks` result"
)]
pub(crate) fn measure_unbunching(v: VehicleRef, s: &Leaves) {
    let c = consist(v);
    if v.current_order()
        .get_depot_action_type()
        .test(OrderDepotActionFlag::Unbunch)
        && c.depot_unbunching_last_departure() > 0
    {
        // `TickCounter - TickCounter` narrowed to `Ticks`.
        let measured_round_trip =
            (s.shared().tick_counter)().wrapping_sub(c.depot_unbunching_last_departure()) as i32;
        if c.round_trip_time() == 0 {
            /* This might be our first round trip. */
            c.set_round_trip_time(measured_round_trip);
        } else {
            /* If we have a previous trip, smooth the effects of outlier trip calculations caused by jams or other interference. */
            // `round_trip_time * 2` is an `int` product before `ClampTo<Ticks>`.
            c.set_round_trip_time(crate::math::clamp(
                measured_round_trip,
                c.round_trip_time() / 2,
                c.round_trip_time().wrapping_mul(2),
            ));
        }
    }
}

/// `Vehicle::AddToShared`: adds this vehicle to a shared vehicle chain. `shared_chain` is a
/// vehicle of the chain with shared vehicles; `!v->IsOrderListShared()`.
#[expect(
    unsafe_code,
    reason = "field-sized access to live vehicle shared-order links"
)]
pub(crate) fn add_to_shared(v: VehicleRef, shared_chain: VehicleRef, s: &Leaves) {
    let orders = vehicle_orders(v);
    let chain = vehicle_orders(shared_chain);
    native_assert!(
        read_field!(orders, previous_shared).is_null()
            && read_field!(orders, next_shared).is_null()
    );

    // `shared_chain->orders`, created here where the chain has none.
    let list = if let Some(list) = order_list(shared_chain) {
        list
    } else {
        native_assert!(read_field!(chain, previous_shared).is_null());
        native_assert!(read_field!(chain, next_shared).is_null());
        let list = new_order_list(shared_chain, |_| {}, s);
        set_order_list(v, Some(list));
        set_order_list(shared_chain, Some(list));
        list
    };

    write_field!(orders, next_shared, read_field!(chain, next_shared));
    write_field!(orders, previous_shared, shared_chain.shell());

    write_field!(chain, next_shared, v.shell());

    if let Some(next) = next_shared(v, s) {
        write_field!(vehicle_orders(next), previous_shared, v.shell());
    }

    list.add_vehicle();
}

/// `Vehicle::RemoveFromShared`: removes the vehicle from the shared order list.
#[expect(
    unsafe_code,
    reason = "field-sized access to live vehicle shared-order links"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original's conversion to `int`"
)]
pub(crate) fn remove_from_shared(v: VehicleRef, s: &Leaves) {
    let orders = vehicle_orders(v);
    // `this->orders` is resolved once: removing the vehicle keeps the list, whose first
    // shared vehicle each `FirstShared()` below rereads.
    let list = list_of(v);
    let first = || record(list.first_shared_shell(), s);
    /* Remember if we were first and the old window number before RemoveVehicle()
     * as this changes first if needed. */
    let first_before = first();
    let were_first = first_before == v;
    let vli = VehicleListIdentifier {
        r#type: VehicleListType::VL_SHARED_ORDERS,
        vtype: v.r#type(),
        company: v.owner(),
        index: first_before.index(s.newgrf()).base(),
    };

    list.remove_vehicle(v);

    if !were_first {
        /* We are not the first shared one, so only relink our previous one. */
        write_field!(
            vehicle_orders(previous_shared_of(v, s)),
            next_shared,
            read_field!(orders, next_shared)
        );
    }

    if let Some(next) = next_shared(v, s) {
        write_field!(
            vehicle_orders(next),
            previous_shared,
            read_field!(orders, previous_shared)
        );
    }

    if list.get_num_vehicles() == 1 {
        /* When there is only one vehicle, remove the shared order list window. */
        close_window_by_id(
            get_window_class_for_vehicle_type(v.r#type()),
            vli.to_window_number(),
            true,
            0,
        );
        invalidate_vehicle_order(
            first(),
            VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
            s,
        );
    } else if were_first {
        /* If we were the first one, update to the new first one.
         * Note: FirstShared() is already the new first */
        // `index.base() | (1U << 31)` passed as the `int` data.
        invalidate_window_data(
            get_window_class_for_vehicle_type(v.r#type()),
            vli.to_window_number(),
            (first().index(s.newgrf()).base() | (1u32 << 31)) as i32,
            false,
        );
    }

    write_field!(orders, next_shared, ptr::null_mut());
    write_field!(orders, previous_shared, ptr::null_mut());
}

/// `Vehicle::DeleteUnreachedImplicitOrders`: delete all implicit orders which were not
/// reached.
pub(crate) fn delete_unreached_implicit_orders(v: VehicleRef, s: &Leaves) {
    let c = consist(v);
    if is_ground_vehicle(v) {
        let mut gv_flags = v.get_ground_vehicle_flags();
        if has_bit(
            gv_flags,
            GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying(),
        ) {
            /* Do not delete orders, only skip them */
            crate::bitmath_func::clr_bit16(
                &mut gv_flags,
                GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying(),
            );
            v.set_ground_vehicle_flags(gv_flags);
            c.set_cur_implicit_order_index(c.cur_real_order_index());
            invalidate_vehicle_order(v, 0, s);
            return;
        }
    }

    // `this->Orders()`: the span holds the list's storage, which DeleteOrder's erasure keeps
    // in place, so its slots stay live, including the retained former last order.
    let list = order_list(v);
    let order = |cur: VehicleOrderID| deref_list(list, v).order(usize::from(cur.base())).view();
    let mut cur = c.cur_implicit_order_index();
    while cur != VehicleOrderID::INVALID_VEH_ORDER_ID {
        if c.cur_implicit_order_index() == c.cur_real_order_index() {
            break;
        }

        if order(cur).is_type(OrderType::OT_IMPLICIT) {
            delete_order(v, c.cur_implicit_order_index(), s);
            /* DeleteOrder does various magic with order_indices, so resync 'order' with 'cur_implicit_order_index' */
        } else {
            let list = deref_list(list, v);
            /* Skip non-implicit orders, e.g. service-orders */
            if cur < list.get_next(cur) {
                c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                    c.cur_implicit_order_index().base().wrapping_add(1),
                ));
            } else {
                /* Wrapped around. */
                c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
            }
            cur = list.get_next(cur);
        }
    }
}

/// The order part of `Vehicle::BeginLoading`: prepare everything to begin the loading when
/// arriving at a station.
#[expect(clippy::too_many_lines, reason = "one function per original body")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversions"
)]
pub(crate) fn begin_loading(v: VehicleRef, s: &Leaves) {
    let c = consist(v);
    if v.current_order().is_type(OrderType::OT_GOTO_STATION)
        && v.current_order().get_destination().to_station_id() == v.last_station_visited()
    {
        delete_unreached_implicit_orders(v, s);

        /* Now both order indices point to the destination station, and we can start loading */
        current_order(v).make_loading(true);
        update_vehicle_timetable(v, true, s);

        /* Furthermore add the Non Stop flag to mark that this station
         * is the actual destination of the vehicle, which is (for example)
         * necessary to be known for HandleTrainLoading to determine
         * whether the train is lost or not; not marking a train lost
         * that arrives at random stations is bad. */
        current_order(v).set_non_stop_type(
            OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate).with(
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoDestination),
            ),
        );
    } else {
        /* We weren't scheduled to stop here. Insert an implicit order
         * to show that we are stopping here.
         * While only groundvehicles have implicit orders, e.g. aircraft might still enter
         * the 'wrong' terminal when skipping orders etc. */
        // `this->orders` is resolved once: nothing below replaces the vehicle's list until
        // `InsertOrder`, after its last read.
        let list = order_list(v);
        let in_list = order_in(list, c.cur_implicit_order_index()).map(OrderRef::view);
        if is_ground_vehicle(v)
            && (in_list.is_none_or(|in_list| {
                !in_list.is_type(OrderType::OT_IMPLICIT)
                    || in_list.get_destination().to_station_id() != v.last_station_visited()
            }))
        {
            let suppress_implicit_orders = has_bit(
                v.get_ground_vehicle_flags(),
                GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying(),
            );
            /* Do not create consecutive duplicates of implicit orders */
            let prev_order = if c.cur_implicit_order_index().base() > 0 {
                order_in(
                    list,
                    VehicleOrderID::from_base(c.cur_implicit_order_index().base() - 1),
                )
            } else if num_orders(list).base() > 1 {
                last_order_in(list)
            } else {
                None
            }
            .map(OrderRef::view);
            if prev_order.is_none_or(|prev_order| {
                (!prev_order.is_type(OrderType::OT_IMPLICIT)
                    && !prev_order.is_type(OrderType::OT_GOTO_STATION))
                    || prev_order.get_destination().to_station_id() != v.last_station_visited()
            }) {
                /* Prefer deleting implicit orders instead of inserting new ones,
                 * so test whether the right order follows later. In case of only
                 * implicit orders treat the last order in the list like an
                 * explicit one, except if the overall number of orders surpasses
                 * IMPLICIT_ORDER_ONLY_CAP. */
                let mut target_index = i32::from(c.cur_implicit_order_index().base());
                let mut found = false;
                while target_index != i32::from(c.cur_real_order_index().base())
                    || num_manual_orders(list).base() == 0
                {
                    // `GetOrder(int)` narrows the index to `VehicleOrderID`.
                    let Some(order) = order_in(list, VehicleOrderID::from_base(target_index as u8))
                        .map(OrderRef::view)
                    else {
                        break; // No orders.
                    };
                    if order.is_type(OrderType::OT_IMPLICIT)
                        && order.get_destination().to_station_id() == v.last_station_visited()
                    {
                        found = true;
                        break;
                    }
                    target_index = target_index.wrapping_add(1);
                    if target_index >= i32::from(deref_list(list, v).get_num_orders().base()) {
                        if num_manual_orders(list).base() == 0
                            && u32::from(num_orders(list).base()) < IMPLICIT_ORDER_ONLY_CAP
                        {
                            break;
                        }
                        target_index = 0;
                    }
                    if target_index == i32::from(c.cur_implicit_order_index().base()) {
                        break; // Avoid infinite loop.
                    }
                }

                if found {
                    if suppress_implicit_orders {
                        /* Skip to the found order */
                        // `int` stored in `VehicleOrderID`.
                        c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                            target_index as u8,
                        ));
                        invalidate_vehicle_order(v, 0, s);
                    } else {
                        /* Delete all implicit orders up to the station we just reached */
                        let list = deref_list(list, v);
                        let mut order = list
                            .order(usize::from(c.cur_implicit_order_index().base()))
                            .view();
                        while !order.is_type(OrderType::OT_IMPLICIT)
                            || order.get_destination().to_station_id() != v.last_station_visited()
                        {
                            if order.is_type(OrderType::OT_IMPLICIT) {
                                delete_order(v, c.cur_implicit_order_index(), s);
                            } else {
                                /* Skip non-implicit orders, e.g. service-orders */
                                c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                                    c.cur_implicit_order_index().base().wrapping_add(1),
                                ));
                            }
                            let next = list.get_order_at(c.cur_implicit_order_index());

                            /* Wrapped around. */
                            order = if let Some(next) = next {
                                next.view()
                            } else {
                                c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
                                native_assert!(
                                    list.get_order_at(c.cur_implicit_order_index()).is_some()
                                );
                                list.order(usize::from(c.cur_implicit_order_index().base()))
                                    .view()
                            };
                        }
                    }
                } else if !suppress_implicit_orders
                    && (match list {
                        None => (s.list_can_allocate_item)() != 0,
                        Some(list) => list.get_num_orders() < MAX_VEH_ORDER_ID,
                    })
                {
                    /* Insert new implicit order */
                    let mut implicit_order = Order::default();
                    implicit_order
                        .edit()
                        .make_implicit(v.last_station_visited());
                    insert_order(v, implicit_order, c.cur_implicit_order_index(), s);
                    if c.cur_implicit_order_index().base() > 0 {
                        c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                            c.cur_implicit_order_index().base() - 1,
                        ));
                    }

                    /* InsertOrder disabled creation of implicit orders for all vehicles with the same implicit order.
                     * Reenable it for this vehicle */
                    assign_suppress_implicit_orders(v, false);
                }
            }
        }
        current_order(v).make_loading(false);
    }
}

/// `GetVehicleCannotUseStationReason(v, st)`: get reason string why this station can't be
/// used by the given vehicle. Returns the string explaining why the vehicle cannot use the
/// station.
#[expect(unsafe_code, reason = "calls the native station usability check")]
fn get_vehicle_cannot_use_station_reason(
    v: VehicleRef,
    st: *const crate::station_type::BaseStation,
    s: &Leaves,
) -> StringID {
    // SAFETY: The live vehicle shell and the station the caller resolved for
    // `CanVehicleUseStation`, which the original passes on unchanged.
    StringID::from_base(unsafe { (s.get_vehicle_cannot_use_station_reason)(v.shell(), st) })
}

/// `OrderGoesToStation`: checks whether the order goes to a station or not, i.e. whether the
/// destination is a station.
fn order_goes_to_station(v: VehicleRef, o: OrderView<'_>) -> bool {
    o.is_type(OrderType::OT_GOTO_STATION)
        || (v.r#type() == VehicleType::VEH_AIRCRAFT
            && o.is_type(OrderType::OT_GOTO_DEPOT)
            && o.get_destination().to_station_id() != StationID::Invalid)
}

/// `DeleteOrderWarnings`: delete all news items regarding defective orders about a vehicle.
/// This could kill still valid warnings (for example about void order when just another
/// order gets added), but assume the company will notice the problems, when they're changing
/// the orders.
fn delete_order_warnings(v: VehicleRef, s: &Leaves) {
    crate::news_func::delete_vehicle_news(v.index(s.newgrf()), AdviceType::Order);
}

/// `Depot::Get(id)->xy`: the strict pool lookup, which asserts natively on an invalid
/// index, and the member read from the depot it returns.
fn depot_get_xy(id: crate::depot_type::DepotID, s: &Leaves) -> TileIndex {
    let d = s.depots().get(id);
    s.depots().xy(d)
}

/// `Order::GetLocation`: returns a tile somewhat representing the order destination (not
/// suitable for pathfinding). `airport` gets the airport tile and not the station location
/// for aircraft. Returns the destination of the order, or `INVALID_TILE` if none.
pub(crate) fn get_location(
    order: OrderView<'_>,
    v: VehicleRef,
    airport: bool,
    s: &Leaves,
) -> TileIndex {
    match order.get_type() {
        OrderType::OT_GOTO_WAYPOINT | OrderType::OT_GOTO_STATION | OrderType::OT_IMPLICIT => {
            if airport && v.r#type() == VehicleType::VEH_AIRCRAFT {
                return TileIndex::from_base((s.station_commands().airport_tile)(
                    crate::station_base::station_get(
                        order.get_destination().to_station_id(),
                        crate::newgrf_airport::runtime(),
                    )
                    .cast(),
                ));
            }
            crate::base_station_base::xy((s.shared().base_station)(order.get_destination().base()))
        }
        OrderType::OT_GOTO_DEPOT => {
            if order.get_destination()
                == DestinationID::from_base(crate::depot_type::DepotID::Invalid.base())
            {
                return TileIndex::INVALID_TILE;
            }
            if v.r#type() == VehicleType::VEH_AIRCRAFT {
                crate::base_station_base::xy(
                    crate::station_base::station_get(
                        order.get_destination().to_station_id(),
                        crate::newgrf_airport::runtime(),
                    )
                    .cast(),
                )
            } else {
                depot_get_xy(order.get_destination().to_depot_id(), s)
            }
        }
        _ => TileIndex::INVALID_TILE,
    }
}

/// `GetOrderDistance`: get the distance between two orders of a vehicle. Conditional orders
/// are resolved and the bigger distance of the two order branches is returned. `prev` is the
/// origin order, `cur` the destination order and `conditional_depth` an internal parameter
/// for resolving conditional orders. `list` is the vehicle's `orders`, resolved once by the
/// caller: no call below replaces it.
#[expect(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the original's conversions"
)]
pub(crate) fn get_order_distance(
    prev: VehicleOrderID,
    cur: VehicleOrderID,
    v: VehicleRef,
    list: Option<OrderListRef>,
    mut conditional_depth: i32,
    s: &Leaves,
) -> u32 {
    native_assert!(list.is_some());
    let orderlist = deref_list(list, v);
    // `orderlist.GetOrders()` indexes the full stored span, not `GetOrderAt`'s narrowed count.
    let orders = |index: VehicleOrderID| orderlist.order(usize::from(index.base())).view();

    if orders(cur).is_type(OrderType::OT_CONDITIONAL) {
        if conditional_depth > i32::from(num_orders(list).base()) {
            return 0;
        }

        conditional_depth = conditional_depth.wrapping_add(1);

        // The `uint` results are taken as `int`, compared, and returned as `uint`.
        {
            let dist1 = get_order_distance(
                prev,
                orders(cur).condition_skip_to_order(),
                v,
                list,
                conditional_depth,
                s,
            ) as i32;
            let dist2 =
                get_order_distance(prev, orderlist.get_next(cur), v, list, conditional_depth, s)
                    as i32;
            return dist1.max(dist2) as u32;
        }
    }

    let prev_tile = get_location(orders(prev), v, true, s);
    let cur_tile = get_location(orders(cur), v, true, s);
    if prev_tile == TileIndex::INVALID_TILE || cur_tile == TileIndex::INVALID_TILE {
        return 0;
    }
    let map = s.shared().map();
    if v.r#type() == VehicleType::VEH_AIRCRAFT {
        map.distance_square(prev_tile, cur_tile)
    } else {
        map.distance_manhattan(prev_tile, cur_tile)
    }
}

/// `InsertOrder`: insert a new order but skip the validation. `new_o` is the new order and
/// `sel_ord` the position the order should be inserted at.
#[expect(unsafe_code, reason = "inserts into a newly created live order vector")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversions"
)]
pub(crate) fn insert_order(v: VehicleRef, new_o: Order, sel_ord: VehicleOrderID, s: &Leaves) {
    /* Create new order and link in list */
    // `v->orders` afterwards: it holds the order, and every shared vehicle holds the same list.
    let list = match order_list(v) {
        None => {
            let list = new_order_list(
                v,
                // SAFETY: The new list's live vector; no handle addresses its orders yet.
                |list| unsafe { (*list.vector()).insert(0, new_o) },
                s,
            );
            set_order_list(v, Some(list));
            list
        }
        Some(list) => {
            list.insert_order_at(new_o, sel_ord, s);
            list
        }
    };

    let first = record(list.first_shared_shell(), s);
    let mut u = Some(first);
    delete_order_warnings(first, s);
    while let Some(shared) = u {
        native_assert!(
            crate::vehicle_base::orders(v.0.as_ptr())
                == crate::vehicle_base::orders(shared.0.as_ptr())
        );
        let c = consist(shared);

        /* If there is added an order before the current one, we need
         * to update the selected order. We do not change implicit/real order indices though.
         * If the new order is between the current implicit order and real order, the implicit order will
         * later skip the inserted order. */
        if sel_ord <= c.cur_real_order_index() {
            let cur = u32::from(c.cur_real_order_index().base()) + 1;
            /* Check if we don't go out of bound */
            if cur < u32::from(list.get_num_orders().base()) {
                // `uint` stored in `VehicleOrderID`; it is below the order count.
                c.set_cur_real_order_index(VehicleOrderID::from_base(cur as u8));
            }
        }
        if sel_ord == c.cur_implicit_order_index() && is_ground_vehicle(shared) {
            /* We are inserting an order just before the current implicit order.
             * We do not know whether we will reach current implicit or the newly inserted order first.
             * So, disable creation of implicit orders until we are on track again. */
            assign_suppress_implicit_orders(shared, true);
        }
        if sel_ord <= c.cur_implicit_order_index() {
            let cur = u32::from(c.cur_implicit_order_index().base()) + 1;
            /* Check if we don't go out of bound */
            if cur < u32::from(list.get_num_orders().base()) {
                // `uint` stored in `VehicleOrderID`; it is below the order count.
                c.set_cur_implicit_order_index(VehicleOrderID::from_base(cur as u8));
            }
        }
        /* Unbunching data is no longer valid. */
        c.reset_depot_unbunching();

        /* Update any possible open window of the vehicle */
        invalidate_vehicle_order(
            shared,
            i32::from(VehicleOrderID::INVALID_VEH_ORDER_ID.base())
                | (i32::from(sel_ord.base()) << 8),
            s,
        );
        u = next_shared(shared, s);
    }

    /* As we insert an order, the order to skip to will be 'wrong'. */
    let mut cur_order_id = VehicleOrderID::from_base(0);
    {
        for index in 0..list.len() {
            let order = list.order(index);
            if order.view().is_type(OrderType::OT_CONDITIONAL) {
                let order_id = order.view().condition_skip_to_order();
                if order_id >= sel_ord {
                    order.set_condition_skip_to_order(VehicleOrderID::from_base(
                        order_id.base().wrapping_add(1),
                    ));
                }
                if order_id == cur_order_id {
                    // `(order_id + 1) % GetNumOrders()` in `int`, narrowed.
                    order.set_condition_skip_to_order(VehicleOrderID::from_base(
                        ((i32::from(order_id.base()) + 1) % i32::from(list.get_num_orders().base()))
                            as u8,
                    ));
                }
            }
            cur_order_id = VehicleOrderID::from_base(cur_order_id.base().wrapping_add(1));
        }
    }

    /* Make sure to rebuild the whole list */
    invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);
}

/// `DecloneOrder`: declone an order-list. `dst` is the vehicle whose orders are deleted.
fn declone_order(dst: VehicleRef, flags: DoCommandFlags, s: &Leaves) {
    if flags.test(DoCommandFlag::Execute) {
        delete_vehicle_orders(dst, false, true, s);
        invalidate_vehicle_order(
            dst,
            VehicleInvalidateWindowData::VIWD_REMOVE_ALL_ORDERS.to_underlying(),
            s,
        );
        invalidate_window_classes_data(get_window_class_for_vehicle_type(dst.r#type()), 0, false);
    }
}

/// `CancelLoadingDueToDeletedOrder`: cancel the current loading order of the vehicle as the
/// order was deleted.
fn cancel_loading_due_to_deleted_order(v: VehicleRef) {
    native_assert!(v.current_order().is_type(OrderType::OT_LOADING));
    /* NON-stop flag is misused to see if a train is in a station that is
     * on its order list or not */
    current_order(v).set_non_stop_type(OrderNonStopFlags::EMPTY);
    /* When full loading, "cancel" that order so the vehicle doesn't
     * stay indefinitely at this station anymore. */
    if v.current_order().is_full_load() {
        current_order(v).set_load_type(OrderLoadType::LoadIfPossible);
    }
}

/// `DeleteOrder`: delete an order but skip the parameter validation. `sel_ord` is the id of
/// the order to be deleted.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversions"
)]
pub(crate) fn delete_order(v: VehicleRef, sel_ord: VehicleOrderID, s: &Leaves) {
    // `v->orders`, which every shared vehicle holds; deleting an order keeps the list.
    let list = list_of(v);
    list.delete_order_at(sel_ord);

    let first = record(list.first_shared_shell(), s);
    let mut u = Some(first);
    delete_order_warnings(first, s);
    while let Some(shared) = u {
        native_assert!(
            crate::vehicle_base::orders(v.0.as_ptr())
                == crate::vehicle_base::orders(shared.0.as_ptr())
        );
        let c = consist(shared);

        if sel_ord == c.cur_real_order_index()
            && shared.current_order().is_type(OrderType::OT_LOADING)
        {
            cancel_loading_due_to_deleted_order(shared);
        }

        if sel_ord < c.cur_real_order_index() {
            c.set_cur_real_order_index(VehicleOrderID::from_base(
                c.cur_real_order_index().base().wrapping_sub(1),
            ));
        } else if sel_ord == c.cur_real_order_index() {
            update_real_order_index_in(shared, Some(list));
        }

        if sel_ord < c.cur_implicit_order_index() {
            c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                c.cur_implicit_order_index().base().wrapping_sub(1),
            ));
        } else if sel_ord == c.cur_implicit_order_index() {
            /* Make sure the index is valid */
            if c.cur_implicit_order_index() >= list.get_num_orders() {
                c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
            }

            /* Skip non-implicit orders for the implicit-order-index (e.g. if the current implicit order was deleted */
            while c.cur_implicit_order_index() != c.cur_real_order_index()
                && !list
                    .order(usize::from(c.cur_implicit_order_index().base()))
                    .view()
                    .is_type(OrderType::OT_IMPLICIT)
            {
                c.set_cur_implicit_order_index(VehicleOrderID::from_base(
                    c.cur_implicit_order_index().base().wrapping_add(1),
                ));
                if c.cur_implicit_order_index() >= list.get_num_orders() {
                    c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
                }
            }
        }
        /* Unbunching data is no longer valid. */
        c.reset_depot_unbunching();

        /* Update any possible open window of the vehicle */
        invalidate_vehicle_order(
            shared,
            i32::from(sel_ord.base())
                | (i32::from(VehicleOrderID::INVALID_VEH_ORDER_ID.base()) << 8),
            s,
        );
        u = next_shared(shared, s);
    }

    /* As we delete an order, the order to skip to will be 'wrong'. */
    let mut cur_order_id = VehicleOrderID::from_base(0);
    {
        for index in 0..list.len() {
            let order = list.order(index);
            if order.view().is_type(OrderType::OT_CONDITIONAL) {
                let mut order_id = i32::from(order.view().condition_skip_to_order().base());
                if order_id >= i32::from(sel_ord.base()) {
                    order_id = (order_id - 1).max(0);
                }
                if order_id == i32::from(cur_order_id.base()) {
                    order_id = (order_id + 1) % i32::from(list.get_num_orders().base());
                }
                // The `int` result stored in `VehicleOrderID`.
                order.set_condition_skip_to_order(VehicleOrderID::from_base(order_id as u8));
            }
            cur_order_id = VehicleOrderID::from_base(cur_order_id.base().wrapping_add(1));
        }
    }

    invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);
}

/// `DeleteVehicleOrders`: delete all orders from a vehicle. With `keep_orderlist` the order
/// list is not freed, only emptied. With `reset_order_indices`, `cur_implicit_order_index`
/// and `cur_real_order_index` are reset and the current full load order is cancelled (if the
/// vehicle is loading); without it, the caller makes sure the order indices are valid after
/// messing with them.
pub(crate) fn delete_vehicle_orders(
    v: VehicleRef,
    keep_orderlist: bool,
    reset_order_indices: bool,
    s: &Leaves,
) {
    delete_order_warnings(v, s);

    let list = order_list(v);
    if list.is_some_and(OrderListRef::is_shared) {
        /* Remove ourself from the shared order list. */
        remove_from_shared(v, s);
        set_order_list(v, None);
    } else if let Some(list) = list {
        /* Remove the orders */
        list.free_chain(keep_orderlist, s);
        if !keep_orderlist {
            set_order_list(v, None);
        }
    }

    let c = consist(v);
    /* Unbunching data is no longer valid. */
    c.reset_depot_unbunching();

    if reset_order_indices {
        c.set_cur_real_order_index(VehicleOrderID::from_base(0));
        c.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
        if v.current_order().is_type(OrderType::OT_LOADING) {
            cancel_loading_due_to_deleted_order(v);
        }
    }
}

/// `CheckAircraftOrderDistance`: check if an aircraft has enough range for an order list.
/// `v_new` is the aircraft to check and `v_order` the vehicle currently holding the order
/// list. True if the aircraft has enough range for the orders.
fn check_aircraft_order_distance(v_new: VehicleRef, v_order: VehicleRef, s: &Leaves) -> bool {
    let aircraft = crate::aircraft::Vehicle::of(v_new, v_new.index(s.newgrf()));
    if aircraft.cached_max_range() == 0 {
        return true;
    }
    // `v_order->orders` is resolved once: nothing below replaces it.
    let list = order_list(v_order);
    if num_orders(list).base() == 0 {
        return true;
    }

    let orderlist = deref_list(list, v_order);

    /* Iterate over all orders to check the distance between all
     * 'goto' orders and their respective next order (of any type). */
    let mut cur = VehicleOrderID::from_base(0);
    while cur < orderlist.get_num_orders() {
        match orderlist.order(usize::from(cur.base())).view().get_type() {
            /* If we don't have a next order, we've reached the end and must check the first order instead. */
            OrderType::OT_GOTO_STATION | OrderType::OT_GOTO_DEPOT | OrderType::OT_GOTO_WAYPOINT
                if get_order_distance(cur, orderlist.get_next(cur), v_order, list, 0, s)
                    > aircraft.cached_max_range_sqr() =>
            {
                return false;
            }
            _ => {}
        }
        cur = VehicleOrderID::from_base(cur.base().wrapping_add(1));
    }

    true
}

/// `CheckOrders`: check the orders of a vehicle, to see if there are invalid orders and
/// stuff.
#[expect(unsafe_code, reason = "reads the process-wide order review setting")]
pub(crate) fn check_orders(v: VehicleRef, s: &Leaves) {
    // SAFETY: The settings catalogue addresses the process-wide setting; one field-sized load.
    let order_review_system = || unsafe { s.shared().settings().order_review_system.read() };
    /* Does the user wants us to check things? */
    if order_review_system() == 0 {
        return;
    }

    /* Do nothing for crashed vehicles */
    if v.vehstatus().test(VehState::Crashed) {
        return;
    }

    /* Do nothing for stopped vehicles if setting is '1' */
    if order_review_system() == 1 && v.vehstatus().test(VehState::Stopped) {
        return;
    }

    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    /* do nothing we we're not the first vehicle in a share-chain */
    if first_shared_in(list, v, s) != Some(v) {
        return;
    }

    /* Only check every 20 days, so that we don't flood the message log */
    if v.owner() == CompanyID::from_base((s.shared().local_company)())
        && v.day_counter().is_multiple_of(20)
    {
        let mut message = StringID::INVALID_STRING_ID;

        /* Check the order list */
        let mut n_st = 0i32;

        if let Some(list) = list {
            for index in 0..list.len() {
                let order = list.order(index).view();
                /* Dummy order? */
                if order.is_type(OrderType::OT_DUMMY) {
                    message = STR_NEWS_VEHICLE_HAS_VOID_ORDER;
                    break;
                }
                /* Does station have a load-bay for this vehicle? */
                if order.is_type(OrderType::OT_GOTO_STATION) {
                    let airports = crate::newgrf_airport::runtime();
                    let st = crate::station_base::station_get(
                        order.get_destination().to_station_id(),
                        airports,
                    )
                    .cast::<crate::station::BaseStation>();

                    n_st = n_st.wrapping_add(1);
                    if !crate::vehicle_func::can_vehicle_use_station(v, st, airports) {
                        message = STR_NEWS_VEHICLE_HAS_INVALID_ENTRY;
                    } else if v.r#type() == VehicleType::VEH_AIRCRAFT
                        && ((s.base.engine)(v).aircraft_veh_info().subtype()
                            & crate::engine_type::AircraftSubTypeBits::AIR_FAST.to_underlying())
                            != 0
                        && airports
                            .aircraft()
                            .airport_flags(crate::station_base::station_airport_get_fta(
                                st, airports,
                            ))
                            .test(crate::airport::AirportFTAClassFlag::ShortStrip)
                        && !crate::cheat::no_jetcrash()
                        && message == StringID::INVALID_STRING_ID
                    {
                        message = STR_NEWS_PLANE_USES_TOO_SHORT_RUNWAY;
                    }
                }
            }
        }

        /* Check if the last and the first order are the same */
        if num_orders(list).base() > 1 {
            let list = deref_list(list, v);

            if list
                .order(0)
                .view()
                .equals(list.order(list.len() - 1).view())
            {
                message = STR_NEWS_VEHICLE_HAS_DUPLICATE_ENTRY;
            }
        }

        /* Do we only have 1 station in our order list? */
        if n_st < 2 && message == StringID::INVALID_STRING_ID {
            message = STR_NEWS_VEHICLE_HAS_TOO_FEW_ORDERS;
        }

        if crate::services_assert::asserting()
            && let Some(list) = list
        {
            list.debug_check_sanity(s);
        }

        /* We don't have a problem */
        if message == StringID::INVALID_STRING_ID {
            return;
        }

        let index = v.index(s.newgrf());
        crate::news_func::add_vehicle_advice_news_item(
            AdviceType::Order,
            &crate::strings_func::get_encoded_string(
                message,
                &[crate::strings_type::StringParameterData::Integer(
                    u64::from(index.base()),
                )],
            ),
            index,
        );
    }
}

/// `RemoveOrderFromAllVehicles`: removes an order from all vehicles. Triggers when, say, a
/// station is removed. `type` is the type of the order (`OT_GOTO_[STATION|DEPOT|WAYPOINT]`)
/// and `destination` a `StationID`, `DepotID` or `WaypointID`. `hangar` is only used for
/// airports in the destination: when false, remove airport and hangar orders; when true,
/// remove either airport or hangar order.
pub(crate) fn remove_order_from_all_vehicles(
    r#type: OrderType,
    destination: DestinationID,
    hangar: bool,
    s: &Leaves,
) {
    /* Aircraft have StationIDs for depot orders and never use DepotIDs
     * This fact is handled specially below
     */

    /* Go through all vehicles */
    let mut from = 0;
    while let Some(v) = (s.shared().vehicle_next)(from) {
        from = v.index(s.newgrf()).base().wrapping_add(1);
        let is_aircraft = v.r#type() == VehicleType::VEH_AIRCRAFT;
        if (if is_aircraft && v.current_order().is_type(OrderType::OT_GOTO_DEPOT) && !hangar {
            OrderType::OT_GOTO_STATION
        } else {
            v.current_order().get_type()
        }) == r#type
            && (!hangar || is_aircraft)
            && v.current_order().get_destination() == destination
        {
            current_order(v).make_dummy();
            set_window_dirty(
                WindowClass::WC_VEHICLE_VIEW,
                WindowNumber::from(v.index(s.newgrf())),
            );
        }

        let Some(list) = order_list(v) else {
            continue;
        };

        /* Clear the order from the order-list */
        // `v->orders` is resolved once: deleting an order keeps the list.
        let mut next_id = VehicleOrderID::from_base(0);
        while next_id < list.get_num_orders() {
            let id = next_id;
            next_id = VehicleOrderID::from_base(id.base().wrapping_add(1));
            let order = list.order(usize::from(id.base()));
            let mut ot = order.view().get_type();
            if ot == OrderType::OT_GOTO_DEPOT
                && order
                    .view()
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::NearestDepot)
            {
                continue;
            }
            if ot == OrderType::OT_GOTO_DEPOT && hangar && !is_aircraft {
                continue; // Not an aircraft? Can't have a hangar order.
            }
            if ot == OrderType::OT_IMPLICIT
                || (is_aircraft && ot == OrderType::OT_GOTO_DEPOT && !hangar)
            {
                ot = OrderType::OT_GOTO_STATION;
            }
            if ot == r#type && order.view().get_destination() == destination {
                /* We want to clear implicit orders, but we don't want to make them
                 * dummy orders. They should just vanish. Also check the actual order
                 * type as ot is currently OT_GOTO_STATION. */
                if order.view().is_type(OrderType::OT_IMPLICIT) {
                    delete_order(v, id, s);
                    next_id = id;
                    continue;
                }

                /* Clear wait time */
                list.update_total_duration(-i32::from(order.view().wait_time()));
                if order.view().is_wait_timetabled() {
                    list.update_timetable_duration(-i32::from(order.view().timetabled_wait()));
                    order.set_wait_timetabled(false);
                }
                order.set_wait_time(0);

                /* Clear order, preserving travel time */
                let travel_timetabled = order.view().is_travel_timetabled();
                order.make_dummy();
                order.set_travel_timetabled(travel_timetabled);

                let mut w = list.get_first_shared_vehicle(s);
                while let Some(shared) = w {
                    /* In GUI, simulate by removing the order and adding it back */
                    invalidate_vehicle_order(
                        shared,
                        i32::from(id.base())
                            | (i32::from(VehicleOrderID::INVALID_VEH_ORDER_ID.base()) << 8),
                        s,
                    );
                    invalidate_vehicle_order(
                        shared,
                        (i32::from(VehicleOrderID::INVALID_VEH_ORDER_ID.base()) << 8)
                            | i32::from(id.base()),
                        s,
                    );
                    w = next_shared(shared, s);
                }
            }
        }
    }

    order_backup_remove_order(r#type, destination, hangar);
}

/// `CheckForValidOrders`: check if a vehicle has any valid orders. False if there are no
/// valid orders; conditional orders are not considered valid destination orders.
#[expect(
    clippy::redundant_closure_for_method_calls,
    reason = "the view's lifetime is per call"
)]
fn check_for_valid_orders(list: Option<OrderListRef>) -> bool {
    any_order_in(list, |order| order.is_goto_order())
}

/// `OrderConditionCompare`: compare the variable and value based on the given comparator.
pub(crate) fn order_condition_compare(
    occ: OrderConditionComparator,
    variable: i32,
    value: i32,
) -> bool {
    match occ {
        OrderConditionComparator::Equal => variable == value,
        OrderConditionComparator::NotEqual => variable != value,
        OrderConditionComparator::LessThan => variable < value,
        OrderConditionComparator::LessThanOrEqual => variable <= value,
        OrderConditionComparator::MoreThan => variable > value,
        OrderConditionComparator::MoreThanOrEqual => variable >= value,
        OrderConditionComparator::IsTrue => variable != 0,
        OrderConditionComparator::IsFalse => variable == 0,
        _ => not_reached(),
    }
}

/// `ProcessConditionalOrder`: process a conditional order and determine the next order.
/// `order` is the order the vehicle currently has. Returns the index of next order to jump
/// to, or `INVALID_VEH_ORDER_ID` to use the next order.
pub(crate) fn process_conditional_order(
    order: OrderView<'_>,
    v: VehicleRef,
    s: &Leaves,
) -> VehicleOrderID {
    if order.get_type() != OrderType::OT_CONDITIONAL {
        return VehicleOrderID::INVALID_VEH_ORDER_ID;
    }

    let occ = order.condition_comparator();
    let value = i32::from(order.condition_value());

    let skip_order = match order.condition_variable() {
        OrderConditionVariable::LoadPercentage => order_condition_compare(
            occ,
            i32::from(crate::vehicle::visits::percent_filled(v, None, s.visits())),
            value,
        ),
        OrderConditionVariable::Reliability => order_condition_compare(
            occ,
            crate::math::to_percent16(u32::from(v.reliability())).cast_signed(),
            value,
        ),
        OrderConditionVariable::MaxReliability => order_condition_compare(
            occ,
            crate::math::to_percent16(u32::from((s.base.engine)(v).reliability())).cast_signed(),
            value,
        ),
        OrderConditionVariable::MaxSpeed => {
            order_condition_compare(occ, v.get_display_max_speed().wrapping_mul(10) / 16, value)
        }
        OrderConditionVariable::Age => order_condition_compare(
            occ,
            crate::timer_game_calendar::date_to_year(v.age()).base(),
            value,
        ),
        OrderConditionVariable::RequiresService => order_condition_compare(
            occ,
            i32::from(crate::vehicle::maintenance::needs_servicing(v, s.base)),
            value,
        ),
        OrderConditionVariable::Unconditionally => true,
        OrderConditionVariable::RemainingLifetime => order_condition_compare(
            occ,
            std::cmp::max(
                crate::timer_game_calendar::date_to_year(
                    v.max_age() - v.age() + CalendarTime::DAYS_IN_LEAP_YEAR - 1,
                ),
                CalendarYear::from_base(0),
            )
            .base(),
            value,
        ),
        _ => not_reached(),
    };

    if skip_order {
        order.condition_skip_to_order()
    } else {
        VehicleOrderID::INVALID_VEH_ORDER_ID
    }
}

/// `UpdateOrderDest`: update the vehicle's destination tile from an order. `order` is the
/// order the vehicle currently has; `conditional_depth` the depth (amount of steps) to go
/// with conditional orders, which prevents infinite loops; `pbs_look_ahead` whether we are
/// forecasting orders for pbs reservations in advance, in which case the order indices must
/// not be modified. Returns true if the order was a new (non-implicit) order.
/// `list` is the vehicle's `orders`, resolved by the caller: nothing in the body or its
/// recursion replaces the vehicle's list.
#[expect(clippy::too_many_lines, reason = "one function per original body")]
pub(crate) fn update_order_dest(
    v: VehicleRef,
    list: Option<OrderListRef>,
    order: OrderView<'_>,
    conditional_depth: i32,
    pbs_look_ahead: bool,
    s: &Leaves,
) -> bool {
    if conditional_depth > i32::from(num_orders(list).base()) {
        current_order(v).free();
        crate::vehicle_base::set_dest_tile(v, TileIndex::from_base(0));
        return false;
    }

    match order.get_type() {
        OrderType::OT_GOTO_STATION => {
            let tile = get_order_station_location(v, order.get_destination().to_station_id(), s);
            crate::vehicle_base::set_dest_tile(v, tile);
            return true;
        }

        OrderType::OT_GOTO_DEPOT => {
            if order
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::Service)
                && !crate::vehicle::maintenance::needs_servicing(v, s.base)
            {
                native_assert!(!pbs_look_ahead);
                update_vehicle_timetable(v, true, s);
                increment_real_order_index(v, s);
            } else if v
                .current_order()
                .get_depot_action_type()
                .test(OrderDepotActionFlag::NearestDepot)
            {
                /* If the vehicle can't find its destination, delay its next search.
                 * In case many vehicles are in this state, use the vehicle index to spread out pathfinder calls. */
                // `v->index % Ticks::DAY_TICKS` compares with the `uint16_t` fraction in `uint`.
                let spread = v.index(s.newgrf()).base() % (DAY_TICKS as u32);
                if !(v.dest_tile() == TileIndex::from_base(0)
                    && u32::from(crate::timer_game_common::economy_date_fract()) != spread)
                {
                    /* We need to search for the nearest depot (hangar). */
                    let c = s.scheduler();
                    let closest_depot = crate::vehicle_base::find_closest_depot(v, c);

                    if closest_depot.found {
                        /* PBS reservations cannot reverse */
                        if pbs_look_ahead && closest_depot.reverse {
                            return false;
                        }

                        crate::vehicle_base::set_dest_tile(v, closest_depot.location);
                        current_order(v).set_destination(closest_depot.destination);

                        /* If there is no depot in front, reverse automatically (trains only) */
                        if v.r#type() == VehicleType::VEH_TRAIN && closest_depot.reverse {
                            reverse_train_direction(v, s);
                        }

                        if v.r#type() == VehicleType::VEH_AIRCRAFT {
                            let a = crate::aircraft::Vehicle::of(v, v.index(s.newgrf()));
                            if a.state()
                                == crate::airport::AirportMovementStates::FLYING.to_underlying()
                                && closest_depot.destination != a.targetairport()
                            {
                                /* The aircraft is now heading for a different hangar than the next in the orders */
                                crate::aircraft::aircraft_next_airport_pos_and_order(
                                    c.aircraft(),
                                    a,
                                );
                            }
                        }
                        return true;
                    }

                    /* If there is no depot, we cannot help PBS either. */
                    if pbs_look_ahead {
                        return false;
                    }

                    update_vehicle_timetable(v, true, s);
                    increment_real_order_index(v, s);
                }
            } else {
                if v.r#type() == VehicleType::VEH_AIRCRAFT {
                    let a = crate::aircraft::Vehicle::of(v, v.index(s.newgrf()));
                    let destination = v.current_order().get_destination();
                    if destination != a.targetairport() {
                        /* The aircraft is now heading for a different hangar than the next in the orders */
                        let tile = get_order_station_location(v, destination.to_station_id(), s);
                        crate::vehicle_base::set_dest_tile(v, tile);
                    }
                } else {
                    crate::vehicle_base::set_dest_tile(
                        v,
                        depot_get_xy(order.get_destination().to_depot_id(), s),
                    );
                }
                return true;
            }
        }

        OrderType::OT_GOTO_WAYPOINT => {
            crate::vehicle_base::set_dest_tile(
                v,
                crate::base_station_base::xy((s.shared().base_station)(
                    order.get_destination().base(),
                )),
            );
            return true;
        }

        OrderType::OT_CONDITIONAL => {
            native_assert!(!pbs_look_ahead);
            let next_order = process_conditional_order(order, v, s);
            if next_order == VehicleOrderID::INVALID_VEH_ORDER_ID {
                update_vehicle_timetable(v, true, s);
                increment_real_order_index(v, s);
            } else {
                let con = consist(v);
                /* Jump to next_order. cur_implicit_order_index becomes exactly that order,
                 * cur_real_order_index might come after next_order. */
                update_vehicle_timetable(v, false, s);
                con.set_cur_real_order_index(next_order);
                con.set_cur_implicit_order_index(next_order);
                update_real_order_index_in(v, list);
                con.set_current_order_time(
                    con.current_order_time().wrapping_add(i32::from(
                        deref_list(list, v)
                            .order(usize::from(con.cur_real_order_index().base()))
                            .view()
                            .timetabled_travel(),
                    )),
                );

                /* Disable creation of implicit orders.
                 * When inserting them we do not know that we would have to make the conditional orders point to them. */
                if is_ground_vehicle(v) {
                    assign_suppress_implicit_orders(v, true);
                }
            }
        }

        _ => {
            crate::vehicle_base::set_dest_tile(v, TileIndex::from_base(0));
            return false;
        }
    }

    let con = consist(v);
    native_assert!(con.cur_implicit_order_index() < num_orders(list));
    native_assert!(con.cur_real_order_index() < num_orders(list));

    /* Get the current order */
    let mut order = order_in(list, con.cur_real_order_index()).map(OrderRef::view);
    if order.is_some_and(|order| order.is_type(OrderType::OT_IMPLICIT)) {
        native_assert!(num_manual_orders(list).base() == 0);
        order = None;
    }

    let Some(order) = order else {
        current_order(v).free();
        crate::vehicle_base::set_dest_tile(v, TileIndex::from_base(0));
        return false;
    };

    current_order(v).copy_assign(order.copied());
    update_order_dest(
        v,
        list,
        order,
        conditional_depth.wrapping_add(1),
        pbs_look_ahead,
        s,
    )
}

/// `v->GetOrderStationLocation(station)`, through the station command table's binding of the
/// virtual.
fn get_order_station_location(v: VehicleRef, station: StationID, s: &Leaves) -> TileIndex {
    TileIndex::from_base((s.station_commands().order_station_location)(
        v,
        station.base(),
    ))
}

/// `Command<CMD_REVERSE_TRAIN_DIRECTION>::Do(DoCommandFlag::Execute, v->index, false)`.
#[expect(unsafe_code, reason = "reads the process-lifetime transaction table")]
fn reverse_train_direction(v: VehicleRef, s: &Leaves) {
    // SAFETY: The maintenance table names the process-lifetime transaction table.
    let build = (unsafe { &*s.maintenance().transaction }.build)();
    let c = s.scheduler();
    let veh_id = v.index(s.newgrf());
    crate::command::command_do_discard(
        s.shared(),
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        |out, flags| {
            crate::train::cmd_reverse_train_direction(
                build,
                out.0,
                flags,
                crate::train::CmdReverseTrainDirection {
                    veh_id,
                    reverse_single_veh: false,
                },
                c.train(),
                c.shared(),
            );
        },
    );
}

/// `ProcessOrders`: handle the orders of a vehicle and determine the next place to go to if
/// needed. Returns true if the vehicle is eligible for reversing (basically only when leaving
/// a station).
pub(crate) fn process_orders(v: VehicleRef, s: &Leaves) -> bool {
    match v.current_order().get_type() {
        OrderType::OT_GOTO_DEPOT => {
            /* Let a depot order in the orderlist interrupt. */
            if !v
                .current_order()
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::PartOfOrders)
            {
                return false;
            }
        }

        OrderType::OT_LOADING => return false,

        OrderType::OT_LEAVESTATION if v.r#type() != VehicleType::VEH_AIRCRAFT => {
            return false;
        }

        _ => {}
    }

    /*
     * Reversing because of order change is allowed only just after leaving a
     * station (and the difficulty setting to allowed, of course)
     * this can be detected because only after OT_LEAVESTATION, current_order
     * will be reset to nothing. (That also happens if no order, but in that case
     * it won't hit the point in code where may_reverse is checked)
     */
    let may_reverse = v.current_order().is_type(OrderType::OT_NOTHING);

    /* Check if we've reached a 'via' destination. */
    if ((v.current_order().is_type(OrderType::OT_GOTO_STATION)
        && v.current_order()
            .get_non_stop_type()
            .test(OrderNonStopFlag::NoDestination))
        || v.current_order().is_type(OrderType::OT_GOTO_WAYPOINT))
        && {
            // One map view for the two tile reads, built only where the original reads them.
            let map = crate::map_func::World::new(s.shared());
            map.is_tile_type(v.tile(), crate::tile_type::TileType::MP_STATION)
                && v.current_order().get_destination().to_station_id()
                    == map.get_station_index(v.tile())
        }
    {
        delete_unreached_implicit_orders(v, s);
        /* We set the last visited station here because we do not want
         * the train to stop at this 'via' station if the next order
         * is a no-non-stop order; in that case not setting the last
         * visited station will cause the vehicle to still stop. */
        v.set_last_station_visited(v.current_order().get_destination().to_station_id());
        update_vehicle_timetable(v, true, s);
        increment_implicit_order_index(v, s);
    }

    /* Get the current order */
    let c = consist(v);
    // `this->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);
    native_assert!(
        c.cur_implicit_order_index().base() == 0
            || c.cur_implicit_order_index()
                < list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders)
    );
    update_real_order_index_in(v, list);

    let mut order = list
        .and_then(|list| list.get_order_at(c.cur_real_order_index()))
        .map(OrderRef::view);
    if order.is_some_and(|order| order.is_type(OrderType::OT_IMPLICIT)) {
        native_assert!(list.map_or(0, |list| list.get_num_manual_orders().base()) == 0);
        order = None;
    }

    /* If no order, do nothing. */
    let order = match order {
        Some(order) if v.r#type() != VehicleType::VEH_AIRCRAFT || check_for_valid_orders(list) => {
            order
        }
        _ => {
            if v.r#type() == VehicleType::VEH_AIRCRAFT {
                /* Aircraft do something vastly different here, so handle separately */
                crate::aircraft::handle_missing_aircraft_orders(
                    s.scheduler().aircraft(),
                    crate::aircraft::Vehicle::of(v, v.index(s.newgrf())),
                );
                return false;
            }

            current_order(v).free();
            crate::vehicle_base::set_dest_tile(v, TileIndex::from_base(0));
            return false;
        }
    };

    /* If it is unchanged, keep it. */
    if order.equals(v.current_order())
        && (v.r#type() == VehicleType::VEH_AIRCRAFT || v.dest_tile() != TileIndex::from_base(0))
        && (v.r#type() != VehicleType::VEH_SHIP
            || !order.is_type(OrderType::OT_GOTO_STATION)
            || ship_station_tile(order.get_destination().to_station_id(), s)
                != TileIndex::INVALID_TILE)
    {
        return false;
    }

    /* Otherwise set it, and determine the destination tile. */
    current_order(v).copy_assign(order.copied());

    invalidate_vehicle_order(
        v,
        VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
        s,
    );
    match v.r#type() {
        VehicleType::VEH_ROAD | VehicleType::VEH_TRAIN => {}

        VehicleType::VEH_AIRCRAFT | VehicleType::VEH_SHIP => {
            set_window_classes_dirty(get_window_class_for_vehicle_type(v.r#type()));
        }

        _ => not_reached(),
    }

    update_order_dest(v, list, order, 0, false, s) && may_reverse
}

/// `Station::Get(st)->ship_station.tile`, read in place through the station command table's
/// `ship_station` accessor.
#[expect(unsafe_code, reason = "field-sized read of a ship station area")]
fn ship_station_tile(st: StationID, s: &Leaves) -> TileIndex {
    let area = (s.station_commands().ship_station_area)(
        crate::station_base::station_get(st, crate::newgrf_airport::runtime()).cast(),
    );
    read_field!(area, tile)
}

/// `CmdInsertOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdInsertOrder<'a> {
    /// ID of the vehicle.
    pub(crate) veh: VehicleID,
    /// The selected order (if any). If the last order is given, the order will be inserted
    /// before that one; the maximum vehicle order id is 254.
    pub(crate) sel_ord: VehicleOrderID,
    /// Order to insert.
    pub(crate) new_order: OrderView<'a>,
}

/// `CmdInsertOrder`: add an order to the orderlist of a vehicle. The cost of this operation
/// or an error is written to `cost`.
#[expect(
    clippy::too_many_lines,
    reason = "the original body, with its comments"
)]
pub(crate) fn cmd_insert_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdInsertOrder<'_>,
) {
    let CmdInsertOrder {
        veh,
        sel_ord,
        new_order,
    } = args;
    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }
    // `v->orders` is resolved once: nothing below replaces the vehicle's list until
    // `InsertOrder`, after its last read.
    let list = order_list(v);

    /* Validate properties we don't want to have different from default as they are set by other commands. */
    if new_order.refit_cargo() != CargoType::CARGO_NO_REFIT
        || new_order.wait_time() != 0
        || new_order.travel_time() != 0
        || new_order.max_speed() != u16::MAX
    {
        return crate::command_func::cmd_error(cost);
    }

    /* Check if the inserted order is to the correct destination (owner, type),
     * and has the correct flags if any */
    match new_order.get_type() {
        OrderType::OT_GOTO_STATION => {
            let st_id = new_order.get_destination().to_station_id();
            let st = (s.catchment().station_if_valid)(st_id);
            if st.is_null() {
                return crate::command_func::cmd_error(cost);
            }

            if base_station_owner(st, s) != Owner::OWNER_NONE {
                cost.ownership(
                    s.commands(),
                    base_station_owner(st, s),
                    TileIndex::from_base(0),
                );
                if cost.failed() {
                    return;
                }
            }

            let airports = crate::newgrf_airport::runtime();
            if !crate::vehicle_func::can_vehicle_use_station(v, st, airports) {
                return cost.error_extra(
                    STR_ERROR_CAN_T_ADD_ORDER,
                    get_vehicle_cannot_use_station_reason(v, st, s),
                );
            }
            let mut u = first_shared_in(list, v, s);
            while let Some(shared) = u {
                if !crate::vehicle_func::can_vehicle_use_station(shared, st, airports) {
                    return cost.error_extra(
                        STR_ERROR_CAN_T_ADD_ORDER_SHARED,
                        get_vehicle_cannot_use_station_reason(shared, st, s),
                    );
                }
                u = next_shared(shared, s);
            }

            /* Non stop only allowed for ground vehicles. */
            if new_order.get_non_stop_type().any() && !is_ground_vehicle(v) {
                return crate::command_func::cmd_error(cost);
            }

            /* Filter invalid load/unload types. */
            match new_order.load_type() {
                OrderLoadType::LoadIfPossible | OrderLoadType::NoLoad => {}

                OrderLoadType::FullLoad | OrderLoadType::FullLoadAny => {
                    if has_unbunching_order(list) {
                        return cost.error(STR_ERROR_UNBUNCHING_NO_FULL_LOAD);
                    }
                }

                _ => return crate::command_func::cmd_error(cost),
            }
            match new_order.unload_type() {
                OrderUnloadType::UnloadIfPossible
                | OrderUnloadType::Unload
                | OrderUnloadType::Transfer
                | OrderUnloadType::NoUnload => {}

                _ => return crate::command_func::cmd_error(cost),
            }

            /* Filter invalid stop locations */
            match new_order.stop_location() {
                OrderStopLocation::NearEnd | OrderStopLocation::Middle => {
                    if v.r#type() != VehicleType::VEH_TRAIN {
                        return crate::command_func::cmd_error(cost);
                    }
                }

                OrderStopLocation::FarEnd => {}

                _ => return crate::command_func::cmd_error(cost),
            }
        }

        OrderType::OT_GOTO_DEPOT => {
            if !new_order
                .get_depot_action_type()
                .test(OrderDepotActionFlag::NearestDepot)
            {
                if v.r#type() == VehicleType::VEH_AIRCRAFT {
                    let st_id = new_order.get_destination().to_station_id();
                    let st = (s.catchment().station_if_valid)(st_id);

                    if st.is_null() {
                        return crate::command_func::cmd_error(cost);
                    }

                    cost.ownership(
                        s.commands(),
                        base_station_owner(st, s),
                        TileIndex::from_base(0),
                    );
                    if cost.failed() {
                        return;
                    }

                    let airports = crate::newgrf_airport::runtime();
                    if !crate::vehicle_func::can_vehicle_use_station(v, st, airports)
                        || !crate::station_base::airport_has_hangar(st, airports)
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                } else {
                    let dp = s
                        .depots()
                        .get_if_valid(new_order.get_destination().to_depot_id());

                    if dp.is_null() {
                        return crate::command_func::cmd_error(cost);
                    }

                    let xy = s.depots().xy(dp);
                    let map = crate::map_func::World::new(s.shared());
                    cost.ownership(s.commands(), map.owner(xy), TileIndex::from_base(0));
                    if cost.failed() {
                        return;
                    }

                    match v.r#type() {
                        VehicleType::VEH_TRAIN => {
                            if !map.is_rail_depot_tile(xy) {
                                return crate::command_func::cmd_error(cost);
                            }
                        }

                        VehicleType::VEH_ROAD => {
                            if !map.is_road_depot_tile(xy) {
                                return crate::command_func::cmd_error(cost);
                            }
                        }

                        VehicleType::VEH_SHIP => {
                            if !map.is_ship_depot_tile(xy) {
                                return crate::command_func::cmd_error(cost);
                            }
                        }

                        _ => return crate::command_func::cmd_error(cost),
                    }
                }
            }

            if new_order.get_non_stop_type().any() && !is_ground_vehicle(v) {
                return crate::command_func::cmd_error(cost);
            }

            /* Check depot order type is valid. */
            let mut depot_order_type = new_order.get_depot_order_type();
            if depot_order_type.test(OrderDepotTypeFlag::PartOfOrders) {
                depot_order_type = depot_order_type.reset(OrderDepotTypeFlag::Service);
            }
            depot_order_type = depot_order_type.reset(OrderDepotTypeFlag::PartOfOrders);
            if depot_order_type.any() {
                return crate::command_func::cmd_error(cost);
            }

            /* Check depot action type is valid. */
            if new_order
                .get_depot_action_type()
                .reset_all(
                    OrderDepotActionFlags::from_element(OrderDepotActionFlag::Halt)
                        .with(OrderDepotActionFlags::from_element(
                            OrderDepotActionFlag::NearestDepot,
                        ))
                        .with(OrderDepotActionFlags::from_element(
                            OrderDepotActionFlag::Unbunch,
                        )),
                )
                .any()
            {
                return crate::command_func::cmd_error(cost);
            }

            /* Vehicles cannot have a "service if needed" order that also has a depot action. */
            if new_order
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::Service)
                && new_order.get_depot_action_type().any_of(
                    OrderDepotActionFlags::from_element(OrderDepotActionFlag::Halt).with(
                        OrderDepotActionFlags::from_element(OrderDepotActionFlag::Unbunch),
                    ),
                )
            {
                return crate::command_func::cmd_error(cost);
            }

            /* Check if we're allowed to have a new unbunching order. */
            if new_order
                .get_depot_action_type()
                .test(OrderDepotActionFlag::Unbunch)
            {
                if has_full_load_order(list) {
                    return cost.error(STR_ERROR_UNBUNCHING_NO_UNBUNCHING_FULL_LOAD);
                }
                if has_unbunching_order(list) {
                    return cost.error(STR_ERROR_UNBUNCHING_ONLY_ONE_ALLOWED);
                }
                if has_conditional_order(list) {
                    return cost.error(STR_ERROR_UNBUNCHING_NO_UNBUNCHING_CONDITIONAL);
                }
            }
        }

        OrderType::OT_GOTO_WAYPOINT => {
            let wp = (s.waypoint_get_if_valid)(new_order.get_destination().base());
            if wp.is_null() {
                return crate::command_func::cmd_error(cost);
            }
            let facilities = s.station_commands().facilities(wp);

            match v.r#type() {
                VehicleType::VEH_TRAIN => {
                    if !facilities.test(crate::station_type::StationFacility::Train) {
                        return cost
                            .error_extra(STR_ERROR_CAN_T_ADD_ORDER, STR_ERROR_NO_RAIL_WAYPOINT);
                    }

                    cost.ownership(
                        s.commands(),
                        base_station_owner(wp, s),
                        TileIndex::from_base(0),
                    );
                    if cost.failed() {
                        return;
                    }
                }

                VehicleType::VEH_ROAD => {
                    if !facilities.test(crate::station_type::StationFacility::BusStop)
                        && !facilities.test(crate::station_type::StationFacility::TruckStop)
                    {
                        return cost
                            .error_extra(STR_ERROR_CAN_T_ADD_ORDER, STR_ERROR_NO_ROAD_WAYPOINT);
                    }

                    cost.ownership(
                        s.commands(),
                        base_station_owner(wp, s),
                        TileIndex::from_base(0),
                    );
                    if cost.failed() {
                        return;
                    }
                }

                VehicleType::VEH_SHIP => {
                    if !facilities.test(crate::station_type::StationFacility::Dock) {
                        return cost.error_extra(STR_ERROR_CAN_T_ADD_ORDER, STR_ERROR_NO_BUOY);
                    }
                    if base_station_owner(wp, s) != Owner::OWNER_NONE {
                        cost.ownership(
                            s.commands(),
                            base_station_owner(wp, s),
                            TileIndex::from_base(0),
                        );
                        if cost.failed() {
                            return;
                        }
                    }
                }

                _ => return crate::command_func::cmd_error(cost),
            }

            /* Order flags can be any of the following for waypoints:
             * [non-stop]
             * non-stop orders (if any) are only valid for trains and road vehicles */
            if new_order.get_non_stop_type().any() && !is_ground_vehicle(v) {
                return crate::command_func::cmd_error(cost);
            }
        }

        OrderType::OT_CONDITIONAL => {
            let skip_to = new_order.condition_skip_to_order();
            if skip_to.base() != 0 && skip_to >= num_orders(list) {
                return crate::command_func::cmd_error(cost); // Always allow jumping to the first (even when there is no order).
            }
            if new_order.condition_variable() >= OrderConditionVariable::End {
                return crate::command_func::cmd_error(cost);
            }
            if has_unbunching_order(list) {
                return cost.error(STR_ERROR_UNBUNCHING_NO_CONDITIONAL);
            }

            let occ = new_order.condition_comparator();
            if occ >= OrderConditionComparator::End {
                return crate::command_func::cmd_error(cost);
            }
            match new_order.condition_variable() {
                OrderConditionVariable::RequiresService => {
                    if occ != OrderConditionComparator::IsTrue
                        && occ != OrderConditionComparator::IsFalse
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                }

                OrderConditionVariable::Unconditionally => {
                    if occ != OrderConditionComparator::Equal {
                        return crate::command_func::cmd_error(cost);
                    }
                    if new_order.condition_value() != 0 {
                        return crate::command_func::cmd_error(cost);
                    }
                }

                variable => {
                    if matches!(
                        variable,
                        OrderConditionVariable::LoadPercentage
                            | OrderConditionVariable::Reliability
                            | OrderConditionVariable::MaxReliability
                    ) && new_order.condition_value() > 100
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                    if occ == OrderConditionComparator::IsTrue
                        || occ == OrderConditionComparator::IsFalse
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                }
            }
        }

        _ => return crate::command_func::cmd_error(cost),
    }

    if sel_ord > num_orders(list) {
        return crate::command_func::cmd_error(cost);
    }

    if num_orders(list) >= MAX_VEH_ORDER_ID {
        return cost.error(STR_ERROR_TOO_MANY_ORDERS);
    }
    if list.is_none() && (s.list_can_allocate_item)() == 0 {
        return cost.error(STR_ERROR_NO_MORE_SPACE_FOR_ORDERS);
    }

    if flags.test(DoCommandFlag::Execute) {
        insert_order(v, new_order.copied(), sel_ord, s);
    }
}

/// `CmdDeleteOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdDeleteOrder {
    /// The ID of the vehicle.
    pub(crate) veh_id: VehicleID,
    /// The order to delete (max 255).
    pub(crate) sel_ord: VehicleOrderID,
}

/// `CmdDeleteOrder`: delete an order from the orderlist of a vehicle.
pub(crate) fn cmd_delete_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdDeleteOrder,
) {
    let CmdDeleteOrder { veh_id, sel_ord } = args;
    let Some(v) = vehicle_get_if_valid(veh_id, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    /* If we did not select an order, we maybe want to de-clone the orders */
    // `v->orders` is resolved once for the two tests.
    let list = order_list(v);
    if sel_ord >= num_orders(list) {
        return declone_order(v, flags, s);
    }

    if order_in(list, sel_ord).is_none() {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        delete_order(v, sel_ord, s);
    }
}

/// `CmdSkipToOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSkipToOrder {
    /// The ID of the vehicle which order is skipped.
    pub(crate) veh_id: VehicleID,
    /// The selected order to which we want to skip.
    pub(crate) sel_ord: VehicleOrderID,
}

/// `CmdSkipToOrder`: goto order of order-list.
pub(crate) fn cmd_skip_to_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdSkipToOrder,
) {
    let CmdSkipToOrder { veh_id, sel_ord } = args;
    let Some(v) = vehicle_get_if_valid(veh_id, s).filter(|v| {
        v.is_primary_vehicle() && sel_ord != consist(*v).cur_implicit_order_index() && {
            let num_orders = get_num_orders(*v);
            sel_ord < num_orders && num_orders.base() >= 2
        }
    }) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    if flags.test(DoCommandFlag::Execute) {
        if v.current_order().is_type(OrderType::OT_LOADING) {
            crate::vehicle::visits::leave_station(v, s.visits());
        }

        let c = consist(v);
        c.set_cur_real_order_index(sel_ord);
        c.set_cur_implicit_order_index(sel_ord);
        update_real_order_index(v);

        /* Unbunching data is no longer valid. */
        c.reset_depot_unbunching();

        invalidate_vehicle_order(
            v,
            VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
            s,
        );

        /* We have an aircraft/ship, they have a mini-schedule, so update them all */
        if v.r#type() == VehicleType::VEH_AIRCRAFT {
            set_window_classes_dirty(WindowClass::WC_AIRCRAFT_LIST);
        }
        if v.r#type() == VehicleType::VEH_SHIP {
            set_window_classes_dirty(WindowClass::WC_SHIPS_LIST);
        }
    }
}

/// `CmdMoveOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdMoveOrder {
    /// The ID of the vehicle.
    pub(crate) veh: VehicleID,
    /// The order to move.
    pub(crate) moving_order: VehicleOrderID,
    /// The target order.
    pub(crate) target_order: VehicleOrderID,
}

/// `CmdMoveOrder`: move an order inside the orderlist. The target order will move one place
/// down in the orderlist if you move the order upwards else it'll move it one place down.
pub(crate) fn cmd_move_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdMoveOrder,
) {
    let CmdMoveOrder {
        veh,
        moving_order,
        target_order,
    } = args;
    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    // `v->orders` is resolved once: moving an order keeps the list.
    let list = order_list(v);

    /* Don't make senseless movements */
    if moving_order >= num_orders(list)
        || target_order >= num_orders(list)
        || moving_order == target_order
        || num_orders(list).base() <= 1
    {
        return crate::command_func::cmd_error(cost);
    }

    /* Don't move an empty order */
    if order_in(list, moving_order).is_none() {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        let list = deref_list(list, v);
        list.move_order(moving_order, target_order);

        /* Update shared list */
        let first = record(list.first_shared_shell(), s);
        let mut u = Some(first);

        delete_order_warnings(first, s);

        let remap = |index: VehicleOrderID| {
            if index == moving_order {
                target_order
            } else if index > moving_order && index <= target_order {
                VehicleOrderID::from_base(index.base().wrapping_sub(1))
            } else if index < moving_order && index >= target_order {
                VehicleOrderID::from_base(index.base().wrapping_add(1))
            } else {
                index
            }
        };
        while let Some(shared) = u {
            let c = consist(shared);
            /* Update the current order.
             * There are multiple ways to move orders, which result in cur_implicit_order_index
             * and cur_real_order_index to not longer make any sense. E.g. moving another
             * real order between them.
             *
             * Basically one could choose to preserve either of them, but not both.
             * While both ways are suitable in this or that case from a human point of view, neither
             * of them makes really sense.
             * However, from an AI point of view, preserving cur_real_order_index is the most
             * predictable and transparent behaviour.
             *
             * With that decision it basically does not matter what we do to cur_implicit_order_index.
             * If we change orders between the implicit- and real-index, the implicit orders are mostly likely
             * completely out-dated anyway. So, keep it simple and just keep cur_implicit_order_index as well.
             * The worst which can happen is that a lot of implicit orders are removed when reaching current_order.
             */
            c.set_cur_real_order_index(remap(c.cur_real_order_index()));
            c.set_cur_implicit_order_index(remap(c.cur_implicit_order_index()));
            /* Unbunching data is no longer valid. */
            c.reset_depot_unbunching();

            native_assert!(
                crate::vehicle_base::orders(v.0.as_ptr())
                    == crate::vehicle_base::orders(shared.0.as_ptr())
            );
            /* Update any possible open window of the vehicle */
            invalidate_vehicle_order(
                shared,
                i32::from(moving_order.base()) | (i32::from(target_order.base()) << 8),
                s,
            );
            u = next_shared(shared, s);
        }

        /* As we move an order, the order to skip to will be 'wrong'. */
        {
            for index in 0..list.len() {
                let order = list.order(index);
                if order.view().is_type(OrderType::OT_CONDITIONAL) {
                    order
                        .set_condition_skip_to_order(remap(order.view().condition_skip_to_order()));
                }
            }
        }

        /* Make sure to rebuild the whole list */
        invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);
    }
}

/// `CmdModifyOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdModifyOrder {
    /// ID of the vehicle.
    pub(crate) veh: VehicleID,
    /// The selected order (if any). If the last order is given, the order will be inserted
    /// before that one; the maximum vehicle order id is 254.
    pub(crate) sel_ord: VehicleOrderID,
    /// What data to modify (`ModifyOrderFlags`).
    pub(crate) mof: ModifyOrderFlags,
    /// The data to modify.
    pub(crate) data: u16,
}

/// `CmdModifyOrder`: modify an order in the orderlist of a vehicle.
#[expect(
    clippy::too_many_lines,
    reason = "the original body, with its comments"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's static_cast to `uint8_t`"
)]
pub(crate) fn cmd_modify_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdModifyOrder,
) {
    let CmdModifyOrder {
        veh,
        sel_ord,
        mof,
        data,
    } = args;
    if mof >= ModifyOrderFlags::MOF_END {
        return crate::command_func::cmd_error(cost);
    }

    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    // `v->orders` is resolved once: modifying an order keeps the list.
    let list = order_list(v);

    /* Is it a valid order? */
    if sel_ord >= num_orders(list) {
        return crate::command_func::cmd_error(cost);
    }

    native_assert!(order_in(list, sel_ord).is_some());
    let order = deref_list(list, v).order(usize::from(sel_ord.base()));
    match order.view().get_type() {
        OrderType::OT_GOTO_STATION => {
            if mof != ModifyOrderFlags::MOF_NON_STOP
                && mof != ModifyOrderFlags::MOF_STOP_LOCATION
                && mof != ModifyOrderFlags::MOF_UNLOAD
                && mof != ModifyOrderFlags::MOF_LOAD
            {
                return crate::command_func::cmd_error(cost);
            }
        }

        OrderType::OT_GOTO_DEPOT => {
            if mof != ModifyOrderFlags::MOF_NON_STOP && mof != ModifyOrderFlags::MOF_DEPOT_ACTION {
                return crate::command_func::cmd_error(cost);
            }
        }

        OrderType::OT_GOTO_WAYPOINT => {
            if mof != ModifyOrderFlags::MOF_NON_STOP {
                return crate::command_func::cmd_error(cost);
            }
        }

        OrderType::OT_CONDITIONAL => {
            if mof != ModifyOrderFlags::MOF_COND_VARIABLE
                && mof != ModifyOrderFlags::MOF_COND_COMPARATOR
                && mof != ModifyOrderFlags::MOF_COND_VALUE
                && mof != ModifyOrderFlags::MOF_COND_DESTINATION
            {
                return crate::command_func::cmd_error(cost);
            }
        }

        _ => return crate::command_func::cmd_error(cost),
    }

    // `static_cast<..>(data)` of the `uint16_t` data to each `uint8_t` enumeration.
    let byte = data as u8;
    match mof {
        ModifyOrderFlags::MOF_NON_STOP => {
            if !is_ground_vehicle(v) {
                return crate::command_func::cmd_error(cost);
            }

            let nonstop_flags = OrderNonStopFlags::from_base(byte);
            if nonstop_flags == order.view().get_non_stop_type() {
                return crate::command_func::cmd_error(cost);
            }

            /* Test for invalid flags. */
            let nonstop_flags = nonstop_flags.reset_all(
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate).with(
                    OrderNonStopFlags::from_element(OrderNonStopFlag::NoDestination),
                ),
            );
            if nonstop_flags.any() {
                return crate::command_func::cmd_error(cost);
            }
        }

        ModifyOrderFlags::MOF_STOP_LOCATION => {
            if v.r#type() != VehicleType::VEH_TRAIN {
                return crate::command_func::cmd_error(cost);
            }
            if data >= u16::from(OrderStopLocation::End.to_underlying()) {
                return crate::command_func::cmd_error(cost);
            }
        }

        ModifyOrderFlags::MOF_UNLOAD => {
            if order
                .view()
                .get_non_stop_type()
                .test(OrderNonStopFlag::NoDestination)
            {
                return crate::command_func::cmd_error(cost);
            }

            let unload_type = OrderUnloadType::from_underlying(byte);
            if unload_type == order.view().unload_type() {
                return crate::command_func::cmd_error(cost);
            }

            /* Test for invalid types. */
            match unload_type {
                OrderUnloadType::UnloadIfPossible
                | OrderUnloadType::Unload
                | OrderUnloadType::Transfer
                | OrderUnloadType::NoUnload => {}

                _ => return crate::command_func::cmd_error(cost),
            }
        }

        ModifyOrderFlags::MOF_LOAD => {
            if order
                .view()
                .get_non_stop_type()
                .test(OrderNonStopFlag::NoDestination)
            {
                return crate::command_func::cmd_error(cost);
            }

            let load_type = OrderLoadType::from_underlying(byte);
            if load_type == order.view().load_type() {
                return crate::command_func::cmd_error(cost);
            }

            /* Test for invalid types. */
            match load_type {
                OrderLoadType::LoadIfPossible | OrderLoadType::NoLoad => {}

                OrderLoadType::FullLoad | OrderLoadType::FullLoadAny => {
                    if has_unbunching_order(list) {
                        return cost.error(STR_ERROR_UNBUNCHING_NO_FULL_LOAD);
                    }
                }

                _ => return crate::command_func::cmd_error(cost),
            }
        }

        ModifyOrderFlags::MOF_DEPOT_ACTION => {
            let depot_action = OrderDepotAction::from_underlying(byte);
            if depot_action >= OrderDepotAction::End {
                return crate::command_func::cmd_error(cost);
            }
            /* Check if we are allowed to add unbunching. We are always allowed to remove it. */
            if depot_action == OrderDepotAction::Unbunch {
                /* Only one unbunching order is allowed in a vehicle's orders. If this order already has an unbunching action, no error is needed. */
                if has_unbunching_order(list)
                    && !order
                        .view()
                        .get_depot_action_type()
                        .test(OrderDepotActionFlag::Unbunch)
                {
                    return cost.error(STR_ERROR_UNBUNCHING_ONLY_ONE_ALLOWED);
                }
                /* We don't allow unbunching if the vehicle has a conditional order. */
                if has_conditional_order(list) {
                    return cost.error(STR_ERROR_UNBUNCHING_NO_UNBUNCHING_CONDITIONAL);
                }
                /* We don't allow unbunching if the vehicle has a full load order. */
                if has_full_load_order(list) {
                    return cost.error(STR_ERROR_UNBUNCHING_NO_UNBUNCHING_FULL_LOAD);
                }
            }
        }

        ModifyOrderFlags::MOF_COND_VARIABLE => {
            let cond_variable = OrderConditionVariable::from_underlying(byte);
            if cond_variable >= OrderConditionVariable::End {
                return crate::command_func::cmd_error(cost);
            }
        }

        ModifyOrderFlags::MOF_COND_COMPARATOR => {
            let cond_comparator = OrderConditionComparator::from_underlying(byte);
            if cond_comparator >= OrderConditionComparator::End {
                return crate::command_func::cmd_error(cost);
            }
            match order.view().condition_variable() {
                OrderConditionVariable::Unconditionally => {
                    return crate::command_func::cmd_error(cost);
                }

                OrderConditionVariable::RequiresService => {
                    if cond_comparator != OrderConditionComparator::IsTrue
                        && cond_comparator != OrderConditionComparator::IsFalse
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                }

                _ => {
                    if cond_comparator == OrderConditionComparator::IsTrue
                        || cond_comparator == OrderConditionComparator::IsFalse
                    {
                        return crate::command_func::cmd_error(cost);
                    }
                }
            }
        }

        ModifyOrderFlags::MOF_COND_VALUE => match order.view().condition_variable() {
            OrderConditionVariable::Unconditionally | OrderConditionVariable::RequiresService => {
                return crate::command_func::cmd_error(cost);
            }

            OrderConditionVariable::LoadPercentage
            | OrderConditionVariable::Reliability
            | OrderConditionVariable::MaxReliability => {
                if data > 100 {
                    return crate::command_func::cmd_error(cost);
                }
            }

            _ => {
                if data > 2047 {
                    return crate::command_func::cmd_error(cost);
                }
            }
        },

        ModifyOrderFlags::MOF_COND_DESTINATION => {
            if data >= u16::from(num_orders(list).base()) {
                return crate::command_func::cmd_error(cost);
            }
        }

        _ => not_reached(),
    }

    if flags.test(DoCommandFlag::Execute) {
        match mof {
            ModifyOrderFlags::MOF_NON_STOP => {
                order.set_non_stop_type(OrderNonStopFlags::from_base(byte));
                if order
                    .view()
                    .get_non_stop_type()
                    .test(OrderNonStopFlag::NoDestination)
                {
                    order.set_refit(CargoType::CARGO_NO_REFIT);
                    order.set_load_type(OrderLoadType::LoadIfPossible);
                    order.set_unload_type(OrderUnloadType::UnloadIfPossible);
                }
            }

            ModifyOrderFlags::MOF_STOP_LOCATION => {
                order.set_stop_location(OrderStopLocation::from_underlying(byte));
            }

            ModifyOrderFlags::MOF_UNLOAD => {
                order.set_unload_type(OrderUnloadType::from_underlying(byte));
            }

            ModifyOrderFlags::MOF_LOAD => {
                order.set_load_type(OrderLoadType::from_underlying(byte));
                if order.view().load_type() == OrderLoadType::NoLoad {
                    order.set_refit(CargoType::CARGO_NO_REFIT);
                }
            }

            ModifyOrderFlags::MOF_DEPOT_ACTION => {
                let halt_and_unbunch =
                    OrderDepotActionFlags::from_element(OrderDepotActionFlag::Halt).with(
                        OrderDepotActionFlags::from_element(OrderDepotActionFlag::Unbunch),
                    );
                match OrderDepotAction::from_underlying(byte) {
                    OrderDepotAction::AlwaysGo => {
                        order.set_depot_order_type(
                            order
                                .view()
                                .get_depot_order_type()
                                .reset(OrderDepotTypeFlag::Service),
                        );
                        order.set_depot_action_type(
                            order
                                .view()
                                .get_depot_action_type()
                                .reset_all(halt_and_unbunch),
                        );
                    }

                    OrderDepotAction::Service => {
                        order.set_depot_order_type(
                            order
                                .view()
                                .get_depot_order_type()
                                .set(OrderDepotTypeFlag::Service),
                        );
                        order.set_depot_action_type(
                            order
                                .view()
                                .get_depot_action_type()
                                .reset_all(halt_and_unbunch),
                        );
                        order.set_refit(CargoType::CARGO_NO_REFIT);
                    }

                    OrderDepotAction::Stop => {
                        order.set_depot_order_type(
                            order
                                .view()
                                .get_depot_order_type()
                                .reset(OrderDepotTypeFlag::Service),
                        );
                        order.set_depot_action_type(
                            order
                                .view()
                                .get_depot_action_type()
                                .set(OrderDepotActionFlag::Halt)
                                .reset(OrderDepotActionFlag::Unbunch),
                        );
                        order.set_refit(CargoType::CARGO_NO_REFIT);
                    }

                    OrderDepotAction::Unbunch => {
                        order.set_depot_order_type(
                            order
                                .view()
                                .get_depot_order_type()
                                .reset(OrderDepotTypeFlag::Service),
                        );
                        order.set_depot_action_type(
                            order
                                .view()
                                .get_depot_action_type()
                                .reset(OrderDepotActionFlag::Halt)
                                .set(OrderDepotActionFlag::Unbunch),
                        );
                    }

                    _ => not_reached(),
                }
            }

            ModifyOrderFlags::MOF_COND_VARIABLE => {
                order.set_condition_variable(OrderConditionVariable::from_underlying(byte));

                let occ = order.view().condition_comparator();
                match order.view().condition_variable() {
                    OrderConditionVariable::Unconditionally => {
                        order.set_condition_comparator(OrderConditionComparator::Equal);
                        order.set_condition_value(0);
                    }

                    OrderConditionVariable::RequiresService => {
                        if occ != OrderConditionComparator::IsTrue
                            && occ != OrderConditionComparator::IsFalse
                        {
                            order.set_condition_comparator(OrderConditionComparator::IsTrue);
                        }
                        order.set_condition_value(0);
                    }

                    variable => {
                        if matches!(
                            variable,
                            OrderConditionVariable::LoadPercentage
                                | OrderConditionVariable::Reliability
                                | OrderConditionVariable::MaxReliability
                        ) && order.view().condition_value() > 100
                        {
                            order.set_condition_value(100);
                        }
                        if occ == OrderConditionComparator::IsTrue
                            || occ == OrderConditionComparator::IsFalse
                        {
                            order.set_condition_comparator(OrderConditionComparator::Equal);
                        }
                    }
                }
            }

            ModifyOrderFlags::MOF_COND_COMPARATOR => {
                order.set_condition_comparator(OrderConditionComparator::from_underlying(byte));
            }

            ModifyOrderFlags::MOF_COND_VALUE => {
                order.set_condition_value(data);
            }

            ModifyOrderFlags::MOF_COND_DESTINATION => {
                order.set_condition_skip_to_order(VehicleOrderID::from_base(byte));
            }

            _ => not_reached(),
        }

        /* Update the windows and full load flags, also for vehicles that share the same order list */
        let list = deref_list(list, v);
        let first = record(list.first_shared_shell(), s);
        let mut u = Some(first);
        delete_order_warnings(first, s);
        while let Some(shared) = u {
            /* Toggle u->current_order "Full load" flag if it changed.
             * However, as the same flag is used for depot orders, check
             * whether we are not going to a depot as there are three
             * cases where the full load flag can be active and only
             * one case where the flag is used for depot orders. In the
             * other cases for the OrderType the flags are not used,
             * so do not care and those orders should not be active
             * when this function is called.
             */
            let sc = consist(shared);
            if sel_ord == sc.cur_real_order_index()
                && (shared.current_order().is_type(OrderType::OT_GOTO_STATION)
                    || shared.current_order().is_type(OrderType::OT_LOADING))
                && shared.current_order().load_type() != order.view().load_type()
            {
                current_order(shared).set_load_type(order.view().load_type());
            }

            /* Unbunching data is no longer valid. */
            sc.reset_depot_unbunching();

            invalidate_vehicle_order(
                shared,
                VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
                s,
            );
            u = next_shared(shared, s);
        }
    }
}

/// `CmdCloneOrder`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdCloneOrder {
    /// Action to perform.
    pub(crate) action: CloneOptions,
    /// Destination vehicle to clone orders to.
    pub(crate) veh_dst: VehicleID,
    /// Source vehicle to clone orders from, if any (none for `CO_UNSHARE`).
    pub(crate) veh_src: VehicleID,
}

/// `CmdCloneOrder`: clone/share/copy an order-list of another vehicle.
#[expect(
    clippy::too_many_lines,
    reason = "the original body, with its comments"
)]
#[expect(
    unsafe_code,
    reason = "deletes an emptied order list or assigns a new order vector"
)]
pub(crate) fn cmd_clone_order(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdCloneOrder,
) {
    let CmdCloneOrder {
        action,
        veh_dst,
        veh_src,
    } = args;
    let Some(dst) = vehicle_get_if_valid(veh_dst, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), dst.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    match action {
        CloneOptions::CO_SHARE => {
            let src = vehicle_get_if_valid(veh_src, s);

            /* Sanity checks */
            let Some(src) = src.filter(|src| {
                src.is_primary_vehicle() && dst.r#type() == src.r#type() && dst != *src
            }) else {
                return crate::command_func::cmd_error(cost);
            };

            cost.ownership(s.commands(), src.owner(), TileIndex::from_base(0));
            if cost.failed() {
                return;
            }

            /* Trucks can't share orders with busses (and visa versa) */
            if src.r#type() == VehicleType::VEH_ROAD
                && crate::road_stop::is_bus(s.shared(), src)
                    != crate::road_stop::is_bus(s.shared(), dst)
            {
                return crate::command_func::cmd_error(cost);
            }

            // Each vehicle's `orders` is resolved once: nothing before the deletion below
            // replaces either list.
            let src_list = order_list(src);
            let dst_list = order_list(dst);

            /* Is the vehicle already in the shared list? */
            if first_shared_in(src_list, src, s) == first_shared_in(dst_list, dst, s) {
                return crate::command_func::cmd_error(cost);
            }

            if let Some(list) = src_list {
                for index in 0..list.len() {
                    let order = list.order(index).view();
                    if !order_goes_to_station(dst, order) {
                        continue;
                    }

                    /* Allow copying unreachable destinations if they were already unreachable for the source.
                     * This is basically to allow cloning / autorenewing / autoreplacing vehicles, while the stations
                     * are temporarily invalid due to reconstruction. */
                    let st_id = order.get_destination().to_station_id();
                    let airports = crate::newgrf_airport::runtime();
                    let st = crate::station_base::station_get(st_id, airports)
                        .cast::<crate::station::BaseStation>();
                    if crate::vehicle_func::can_vehicle_use_station(src, st, airports)
                        && !crate::vehicle_func::can_vehicle_use_station(dst, st, airports)
                    {
                        return cost.error_extra(
                            STR_ERROR_CAN_T_COPY_SHARE_ORDER,
                            get_vehicle_cannot_use_station_reason(dst, st, s),
                        );
                    }
                }
            }

            /* Check for aircraft range limits. */
            if dst.r#type() == VehicleType::VEH_AIRCRAFT
                && !check_aircraft_order_distance(dst, src, s)
            {
                return cost.error(STR_ERROR_AIRCRAFT_NOT_ENOUGH_RANGE);
            }

            if src_list.is_none() && (s.list_can_allocate_item)() == 0 {
                return cost.error(STR_ERROR_NO_MORE_SPACE_FOR_ORDERS);
            }

            if flags.test(DoCommandFlag::Execute) {
                /* If the destination vehicle had a OrderList, destroy it.
                 * We only reset the order indices, if the new orders are obviously different.
                 * (We mainly do this to keep the order indices valid and in range.) */
                delete_vehicle_orders(dst, false, num_orders(dst_list) != num_orders(src_list), s);

                set_order_list(dst, src_list);

                /* Link this vehicle in the shared-list */
                add_to_shared(dst, src, s);

                invalidate_vehicle_order(
                    dst,
                    VehicleInvalidateWindowData::VIWD_REMOVE_ALL_ORDERS.to_underlying(),
                    s,
                );
                invalidate_vehicle_order(
                    src,
                    VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
                    s,
                );

                invalidate_window_classes_data(
                    get_window_class_for_vehicle_type(dst.r#type()),
                    0,
                    false,
                );
            }
        }

        CloneOptions::CO_COPY => {
            let src = vehicle_get_if_valid(veh_src, s);

            /* Sanity checks */
            let Some(src) = src.filter(|src| {
                src.is_primary_vehicle() && dst.r#type() == src.r#type() && dst != *src
            }) else {
                return crate::command_func::cmd_error(cost);
            };

            cost.ownership(s.commands(), src.owner(), TileIndex::from_base(0));
            if cost.failed() {
                return;
            }

            // Each vehicle's `orders` is resolved once: nothing before the deletion below
            // replaces either list.
            let src_list = order_list(src);
            let dst_list = order_list(dst);

            /* Trucks can't copy all the orders from busses (and visa versa),
             * and neither can helicopters and aircraft. */
            if let Some(list) = src_list {
                for index in 0..list.len() {
                    let order = list.order(index).view();
                    if !order_goes_to_station(dst, order) {
                        continue;
                    }
                    let st_id = order.get_destination().to_station_id();
                    let airports = crate::newgrf_airport::runtime();
                    let st = crate::station_base::station_get(st_id, airports)
                        .cast::<crate::station::BaseStation>();
                    if !crate::vehicle_func::can_vehicle_use_station(dst, st, airports) {
                        return cost.error_extra(
                            STR_ERROR_CAN_T_COPY_SHARE_ORDER,
                            get_vehicle_cannot_use_station_reason(dst, st, s),
                        );
                    }
                }
            }

            /* Check for aircraft range limits. */
            if dst.r#type() == VehicleType::VEH_AIRCRAFT
                && !check_aircraft_order_distance(dst, src, s)
            {
                return cost.error(STR_ERROR_AIRCRAFT_NOT_ENOUGH_RANGE);
            }

            /* make sure there are orders available */
            if (s.list_can_allocate_item)() == 0 {
                return cost.error(STR_ERROR_NO_MORE_SPACE_FOR_ORDERS);
            }

            if flags.test(DoCommandFlag::Execute) {
                /* If the destination vehicle had an order list, destroy the chain but keep the OrderList.
                 * We only reset the order indices, if the new orders are obviously different.
                 * (We mainly do this to keep the order indices valid and in range.) */
                delete_vehicle_orders(dst, true, num_orders(dst_list) != num_orders(src_list), s);

                let mut dst_orders: Vec<Order> = Vec::new();
                if let Some(list) = src_list {
                    for index in 0..list.len() {
                        dst_orders.push(list.order(index).view().copied());
                    }
                }

                if let Some(list) = order_list(dst) {
                    native_assert!(list.get_num_orders().base() == 0);
                    native_assert!(!list.is_shared());
                    // SAFETY: The emptied, unshared list's live shell, deleted once.
                    unsafe {
                        (s.delete_list)(list.shell());
                    }
                }

                native_assert!((s.list_can_allocate_item)() != 0);
                let list = new_order_list(
                    dst,
                    // SAFETY: The new list's live vector and the local copies outside it.
                    |list| unsafe {
                        (*list.vector()).assign(dst_orders.as_ptr(), dst_orders.len());
                    },
                    s,
                );
                set_order_list(dst, Some(list));

                invalidate_vehicle_order(
                    dst,
                    VehicleInvalidateWindowData::VIWD_REMOVE_ALL_ORDERS.to_underlying(),
                    s,
                );

                invalidate_window_classes_data(
                    get_window_class_for_vehicle_type(dst.r#type()),
                    0,
                    false,
                );
            }
        }

        CloneOptions::CO_UNSHARE => declone_order(dst, flags, s),
        _ => crate::command_func::cmd_error(cost),
    }
}

/// `CmdOrderRefit`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdOrderRefit {
    /// `VehicleIndex` of the vehicle having the order.
    pub(crate) veh: VehicleID,
    /// Number of order to modify.
    pub(crate) order_number: VehicleOrderID,
    /// `CargoType`.
    pub(crate) cargo: CargoType,
}

/// `CmdOrderRefit`: add/remove refit orders from an order.
pub(crate) fn cmd_order_refit(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdOrderRefit,
) {
    let CmdOrderRefit {
        veh,
        order_number,
        cargo,
    } = args;
    if cargo >= CargoType::NUM_CARGO
        && cargo != CargoType::CARGO_NO_REFIT
        && cargo != CargoType::CARGO_AUTO_REFIT
    {
        return crate::command_func::cmd_error(cost);
    }

    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    let Some(order) = order_in(list, order_number) else {
        return crate::command_func::cmd_error(cost);
    };

    /* Automatic refit cargo is only supported for goto station orders. */
    if cargo == CargoType::CARGO_AUTO_REFIT && !order.view().is_type(OrderType::OT_GOTO_STATION) {
        return crate::command_func::cmd_error(cost);
    }

    if order.view().load_type() == OrderLoadType::NoLoad {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        order.set_refit(cargo);

        /* Make the depot order an 'always go' order. */
        if cargo != CargoType::CARGO_NO_REFIT && order.view().is_type(OrderType::OT_GOTO_DEPOT) {
            order.set_depot_order_type(
                order
                    .view()
                    .get_depot_order_type()
                    .reset(OrderDepotTypeFlag::Service),
            );
            order.set_depot_action_type(
                order
                    .view()
                    .get_depot_action_type()
                    .reset(OrderDepotActionFlag::Halt),
            );
        }

        let mut u = first_shared_in(list, v, s);
        while let Some(shared) = u {
            /* Update any possible open window of the vehicle */
            invalidate_vehicle_order(
                shared,
                VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
                s,
            );

            /* If the vehicle already got the current depot set as current order, then update current order as well */
            if consist(shared).cur_real_order_index() == order_number
                && shared
                    .current_order()
                    .get_depot_order_type()
                    .test(OrderDepotTypeFlag::PartOfOrders)
            {
                current_order(shared).set_refit(cargo);
            }
            u = next_shared(shared, s);
        }
    }
}

/// `GetStartTickFromDate`: get the `TimerGameTick::TickCounter` tick of a given date.
/// `start_date` is the date when the timetable starts; returns the first tick of this date.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original's conversion to `TickCounter`"
)]
pub(crate) fn get_start_tick_from_date(start_date: EconomyDate, s: &Leaves) -> TickCounter {
    /* Calculate the offset in ticks from the current date. */
    let mut tick_offset: Ticks = (start_date - crate::timer_game_common::economy_date())
        .base()
        .wrapping_mul(DAY_TICKS);

    /* Compensate for the current date_fract. */
    tick_offset =
        tick_offset.wrapping_sub(i32::from(crate::timer_game_common::economy_date_fract()));

    /* Return the current tick plus the offset. */
    // `TickCounter + Ticks`: the `int32_t` offset converts to `uint64_t`.
    (s.shared().tick_counter)().wrapping_add(tick_offset as TickCounter)
}

/// `GetDateFromStartTick`: get a date from a given start tick of timetable. `start_tick` is
/// the `TimerGameTick::TickCounter` when the timetable starts; returns the date when we reach
/// this tick.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `Ticks` result"
)]
pub(crate) fn get_date_from_start_tick(start_tick: TickCounter, s: &Leaves) -> EconomyDate {
    /* Calculate the offset in ticks from the current counter tick. */
    // `TickCounter - TickCounter` narrowed to `Ticks`.
    let mut tick_offset = start_tick.wrapping_sub((s.shared().tick_counter)()) as Ticks;

    /* Compensate for the current date_fract. */
    tick_offset =
        tick_offset.wrapping_add(i32::from(crate::timer_game_common::economy_date_fract()));

    /* Return the current date plus the offset in days. */
    crate::timer_game_common::economy_date() + tick_offset / DAY_TICKS
}

/// `GetStartTickFromDate`, for the C++ callers.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_orders_start_tick(start_date: i32, s: &'static Leaves) -> u64 {
    get_start_tick_from_date(EconomyDate::from_base(start_date), s)
}
/// `GetDateFromStartTick`, for the C++ callers.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_orders_start_date(start_tick: u64, s: &'static Leaves) -> i32 {
    get_date_from_start_tick(start_tick, s).base()
}

/// `ChangeTimetable`: change/update a particular timetable entry. `order_number` is the index
/// of the timetable in the order list, `val` the new data of the timetable entry, `mtf` which
/// part of the timetable entry to change and `timetabled` whether the new value is explicitly
/// timetabled.
fn change_timetable(
    v: VehicleRef,
    order_number: VehicleOrderID,
    val: u16,
    mtf: ModifyTimetableFlags,
    timetabled: bool,
    s: &Leaves,
) {
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);
    native_assert!(order_in(list, order_number).is_some());
    let order = deref_list(list, v).order(usize::from(order_number.base()));
    let mut total_delta = 0i32;
    let mut timetable_delta = 0i32;

    match mtf {
        ModifyTimetableFlags::MTF_WAIT_TIME => {
            total_delta = i32::from(val) - i32::from(order.view().wait_time());
            timetable_delta = i32::from(if timetabled { val } else { 0 })
                - i32::from(order.view().timetabled_wait());
            order.set_wait_time(val);
            order.set_wait_timetabled(timetabled);
        }

        ModifyTimetableFlags::MTF_TRAVEL_TIME => {
            total_delta = i32::from(val) - i32::from(order.view().travel_time());
            timetable_delta = i32::from(if timetabled { val } else { 0 })
                - i32::from(order.view().timetabled_travel());
            order.set_travel_time(val);
            order.set_travel_timetabled(timetabled);
        }

        ModifyTimetableFlags::MTF_TRAVEL_SPEED => {
            order.set_max_speed(val);
        }

        _ => not_reached(),
    }
    let list = deref_list(list, v);
    list.update_total_duration(total_delta);
    list.update_timetable_duration(timetable_delta);

    let mut u = list.get_first_shared_vehicle(s);
    while let Some(v) = u {
        if consist(v).cur_real_order_index() == order_number
            && v.current_order().equals(order.view())
        {
            let current = current_order(v);
            match mtf {
                ModifyTimetableFlags::MTF_WAIT_TIME => {
                    current.set_wait_time(val);
                    current.set_wait_timetabled(timetabled);
                }

                ModifyTimetableFlags::MTF_TRAVEL_TIME => {
                    current.set_travel_time(val);
                    current.set_travel_timetabled(timetabled);
                }

                ModifyTimetableFlags::MTF_TRAVEL_SPEED => {
                    current.set_max_speed(val);
                }

                _ => not_reached(),
            }
        }
        set_window_dirty(
            WindowClass::WC_VEHICLE_TIMETABLE,
            WindowNumber::from(v.index(s.newgrf())),
        );
        u = next_shared(v, s);
    }
}

/// `CmdChangeTimetable`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeTimetable {
    /// Vehicle with the orders to change.
    pub(crate) veh: VehicleID,
    /// Order index to modify.
    pub(crate) order_number: VehicleOrderID,
    /// Timetable data to change (`ModifyTimetableFlags`).
    pub(crate) mtf: ModifyTimetableFlags,
    /// The data to modify as specified by `mtf`: 0 to clear times, `UINT16_MAX` to clear the
    /// speed limit.
    pub(crate) data: u16,
}

/// `CmdChangeTimetable`: change timetable data of an order.
#[expect(clippy::too_many_lines, reason = "one function per original body")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversions"
)]
pub(crate) fn cmd_change_timetable(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdChangeTimetable,
) {
    let CmdChangeTimetable {
        veh,
        order_number,
        mtf,
        data,
    } = args;
    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    let Some(order) =
        order_in(list, order_number).filter(|order| !order.view().is_type(OrderType::OT_IMPLICIT))
    else {
        return crate::command_func::cmd_error(cost);
    };

    if mtf >= ModifyTimetableFlags::MTF_END {
        return crate::command_func::cmd_error(cost);
    }

    let mut wait_time = i32::from(order.view().wait_time());
    let mut travel_time = i32::from(order.view().travel_time());
    let mut max_speed = i32::from(order.view().max_speed());
    match mtf {
        ModifyTimetableFlags::MTF_WAIT_TIME => wait_time = i32::from(data),

        ModifyTimetableFlags::MTF_TRAVEL_TIME => travel_time = i32::from(data),

        ModifyTimetableFlags::MTF_TRAVEL_SPEED => {
            max_speed = i32::from(data);
            if max_speed == 0 {
                max_speed = i32::from(u16::MAX); // Disable speed limit.
            }
        }

        _ => not_reached(),
    }

    if wait_time != i32::from(order.view().wait_time()) {
        match order.view().get_type() {
            OrderType::OT_GOTO_STATION => {
                if order
                    .view()
                    .get_non_stop_type()
                    .test(OrderNonStopFlag::NoDestination)
                {
                    return cost.error(STR_ERROR_TIMETABLE_NOT_STOPPING_HERE);
                }
            }

            OrderType::OT_CONDITIONAL => {}

            _ => return cost.error(STR_ERROR_TIMETABLE_ONLY_WAIT_AT_STATIONS),
        }
    }

    if travel_time != i32::from(order.view().travel_time())
        && order.view().is_type(OrderType::OT_CONDITIONAL)
    {
        return crate::command_func::cmd_error(cost);
    }
    if max_speed != i32::from(order.view().max_speed())
        && (order.view().is_type(OrderType::OT_CONDITIONAL)
            || v.r#type() == VehicleType::VEH_AIRCRAFT)
    {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        // The `int` times are the `uint16_t` data or member values they were read from.
        match mtf {
            ModifyTimetableFlags::MTF_WAIT_TIME => {
                /* Set time if changing the value or confirming an estimated time as timetabled. */
                if wait_time != i32::from(order.view().wait_time())
                    || (wait_time > 0 && !order.view().is_wait_timetabled())
                {
                    change_timetable(
                        v,
                        order_number,
                        wait_time as u16,
                        ModifyTimetableFlags::MTF_WAIT_TIME,
                        wait_time > 0,
                        s,
                    );
                }
            }

            ModifyTimetableFlags::MTF_TRAVEL_TIME => {
                /* Set time if changing the value or confirming an estimated time as timetabled. */
                if travel_time != i32::from(order.view().travel_time())
                    || (travel_time > 0 && !order.view().is_travel_timetabled())
                {
                    change_timetable(
                        v,
                        order_number,
                        travel_time as u16,
                        ModifyTimetableFlags::MTF_TRAVEL_TIME,
                        travel_time > 0,
                        s,
                    );
                }
            }

            ModifyTimetableFlags::MTF_TRAVEL_SPEED
                if max_speed != i32::from(order.view().max_speed()) =>
            {
                change_timetable(
                    v,
                    order_number,
                    max_speed as u16,
                    ModifyTimetableFlags::MTF_TRAVEL_SPEED,
                    max_speed != i32::from(u16::MAX),
                    s,
                );
            }

            _ => {}
        }

        /* Unbunching data is no longer valid for any vehicle in this shared order group. */
        let mut u = first_shared_in(list, v, s);
        while let Some(shared) = u {
            consist(shared).reset_depot_unbunching();
            u = next_shared(shared, s);
        }
    }
}

/// `CmdBulkChangeTimetable`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBulkChangeTimetable {
    /// Vehicle with the orders to change.
    pub(crate) veh: VehicleID,
    /// Timetable data to change (`ModifyTimetableFlags`).
    pub(crate) mtf: ModifyTimetableFlags,
    /// The data to modify as specified by `mtf`: 0 to clear times, `UINT16_MAX` to clear the
    /// speed limit.
    pub(crate) data: u16,
}

/// `CmdBulkChangeTimetable`: change timetable data of all orders of a vehicle.
pub(crate) fn cmd_bulk_change_timetable(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdBulkChangeTimetable,
) {
    let CmdBulkChangeTimetable { veh, mtf, data } = args;
    let Some(v) = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle()) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    if mtf >= ModifyTimetableFlags::MTF_END {
        return crate::command_func::cmd_error(cost);
    }
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    if num_orders(list).base() == 0 {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        let mut order_number = VehicleOrderID::from_base(0);
        while order_number < num_orders(list) {
            let order = order_in(list, order_number);
            if order.is_some_and(|order| !order.view().is_type(OrderType::OT_IMPLICIT)) {
                crate::command::command_do_discard(
                    s.shared(),
                    DoCommandFlags::from_element(DoCommandFlag::Execute),
                    |out, flags| {
                        cmd_change_timetable(
                            s,
                            out,
                            flags,
                            CmdChangeTimetable {
                                veh: v.index(s.newgrf()),
                                order_number,
                                mtf,
                                data,
                            },
                        );
                    },
                );
            }
            order_number = VehicleOrderID::from_base(order_number.base().wrapping_add(1));
        }
    }
}

/// `CmdSetVehicleOnTime`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetVehicleOnTime {
    /// Vehicle with the orders to change.
    pub(crate) veh: VehicleID,
    /// Set to reset the late counter for all vehicles sharing the orders.
    pub(crate) apply_to_group: bool,
}

/// `CmdSetVehicleOnTime`: clear the lateness counter to make the vehicle on time.
pub(crate) fn cmd_set_vehicle_on_time(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdSetVehicleOnTime,
) {
    let CmdSetVehicleOnTime {
        veh,
        apply_to_group,
    } = args;
    let v = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle());
    // `v->orders` is resolved once, in the lookup's own test.
    let (Some(v), Some(list)) = (v, v.and_then(order_list)) else {
        return crate::command_func::cmd_error(cost);
    };
    let c = consist(v);

    /* A vehicle can't be late if its timetable hasn't started.
     * If we're setting all vehicles in the group, we handle that below. */
    if !apply_to_group && !c.vehicle_flags().test(VehicleFlag::TimetableStarted) {
        return cost.error(STR_ERROR_TIMETABLE_NOT_STARTED);
    }

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    if flags.test(DoCommandFlag::Execute) {
        if apply_to_group {
            let mut most_late = 0i32;
            let mut u = list.get_first_shared_vehicle(s);
            while let Some(shared) = u {
                u = next_shared(shared, s);
                /* A vehicle can't be late if its timetable hasn't started. */
                if !c.vehicle_flags().test(VehicleFlag::TimetableStarted) {
                    continue;
                }

                let sc = consist(shared);
                if sc.lateness_counter() > most_late {
                    most_late = sc.lateness_counter();
                }

                /* Unbunching data is no longer valid. */
                sc.reset_depot_unbunching();
            }
            if most_late > 0 {
                let mut u = list.get_first_shared_vehicle(s);
                while let Some(shared) = u {
                    u = next_shared(shared, s);
                    /* A vehicle can't be late if its timetable hasn't started. */
                    if !c.vehicle_flags().test(VehicleFlag::TimetableStarted) {
                        continue;
                    }

                    let sc = consist(shared);
                    sc.set_lateness_counter(sc.lateness_counter().wrapping_sub(most_late));
                    set_window_dirty(
                        WindowClass::WC_VEHICLE_TIMETABLE,
                        WindowNumber::from(shared.index(s.newgrf())),
                    );
                }
            }
        } else {
            c.set_lateness_counter(0);
            /* Unbunching data is no longer valid. */
            c.reset_depot_unbunching();
            set_window_dirty(
                WindowClass::WC_VEHICLE_TIMETABLE,
                WindowNumber::from(v.index(s.newgrf())),
            );
        }
    }
}

/// `VehicleTimetableSorter`: order vehicles based on their timetable. The vehicles will be
/// sorted in order they would reach the first station. True where `a` sorts before `b`.
fn vehicle_timetable_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let (ac, bc) = (consist(a), consist(b));
    let mut a_order = ac.cur_real_order_index();
    let mut b_order = bc.cur_real_order_index();
    let j = i32::from(b_order.base()) - i32::from(a_order.base());

    /* Are we currently at an ordered station (un)loading? */
    let a_load = a.current_order().is_type(OrderType::OT_LOADING)
        && a.current_order().get_non_stop_type().any();
    let b_load = b.current_order().is_type(OrderType::OT_LOADING)
        && b.current_order().get_non_stop_type().any();

    /* If the current order is not loading at the ordered station, decrease the order index by one since we have
     * not yet arrived at the station (and thus the timetable entry; still in the travelling of the previous one).
     * Since the ?_order variables are unsigned the -1 will flow under and place the vehicles going to order #0 at
     * the begin of the list with vehicles arriving at #0. */
    if !a_load {
        a_order = VehicleOrderID::from_base(a_order.base().wrapping_sub(1));
    }
    if !b_load {
        b_order = VehicleOrderID::from_base(b_order.base().wrapping_sub(1));
    }

    /* First check the order index that accounted for loading, then just the raw one. */
    let i = i32::from(b_order.base()) - i32::from(a_order.base());
    if i != 0 {
        return i < 0;
    }
    if j != 0 {
        return j < 0;
    }

    /* Look at the time we spent in this order; the higher, the closer to its destination. */
    let i = bc
        .current_order_time()
        .wrapping_sub(ac.current_order_time());
    if i != 0 {
        return i < 0;
    }

    /* If all else is equal, use some unique index to sort it the same way. */
    b.unitnumber() < a.unitnumber()
}

/// `CmdSetTimetableStart`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetTimetableStart {
    /// Vehicle ID.
    pub(crate) veh_id: VehicleID,
    /// Set to set timetable start for all vehicles sharing this order.
    pub(crate) timetable_all: bool,
    /// The `TimerGameTick::counter` tick when the timetable starts.
    pub(crate) start_tick: u64,
}

/// `CmdSetTimetableStart`: set the start date of the timetable.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the original's conversion to `TickCounter`"
)]
pub(crate) fn cmd_set_timetable_start(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdSetTimetableStart,
) {
    let CmdSetTimetableStart {
        veh_id,
        timetable_all,
        start_tick,
    } = args;
    let v = vehicle_get_if_valid(veh_id, s).filter(|v| v.is_primary_vehicle());
    // `v->orders` is resolved once, in the lookup's own test.
    let (Some(v), Some(list)) = (v, v.and_then(order_list)) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    let total_duration = list.get_timetable_total_duration();

    let start_date = get_date_from_start_tick(start_tick, s);

    /* Don't let a timetable start at an invalid date. */
    if start_date < EconomyDate::from_base(0) || start_date > EconomyTime::MAX_DATE {
        return crate::command_func::cmd_error(cost);
    }

    /* Don't let a timetable start more than 15 years into the future... */
    if start_date - crate::timer_game_common::economy_date()
        > crate::timer_game_economy::date_at_start_of_year(
            crate::timetable::MAX_TIMETABLE_START_YEARS,
        )
    {
        return crate::command_func::cmd_error(cost);
    }
    /* ...or 1 year in the past. */
    if crate::timer_game_common::economy_date() - start_date
        > EconomyDate::from_base(EconomyTime::DAYS_IN_LEAP_YEAR)
    {
        return crate::command_func::cmd_error(cost);
    }

    /* If trying to distribute start dates over a shared order group, we need to know the total duration. */
    if timetable_all && !list.is_complete_timetable() {
        return cost.error(STR_ERROR_TIMETABLE_INCOMPLETE);
    }

    /* Don't allow invalid start dates for other vehicles in the shared order group. */
    if timetable_all && start_date + total_duration / DAY_TICKS > EconomyTime::MAX_DATE {
        return crate::command_func::cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        let mut vehs: Vec<VehicleRef> = Vec::new();

        if timetable_all {
            let mut w = list.get_first_shared_vehicle(s);
            while let Some(shared) = w {
                vehs.push(shared);
                w = next_shared(shared, s);
            }
        } else {
            vehs.push(v);
        }

        // `(uint)vehs.size()` stored in `int`.
        let num_vehs = vehs.len() as i32;

        if num_vehs >= 2 {
            // The sorter is a strict total order over the shared vehicles, whose unit numbers
            // differ, so every correct sort gives `std::sort`'s result.
            vehs.sort_unstable_by(|a, b| {
                if vehicle_timetable_sorter(*a, *b) {
                    std::cmp::Ordering::Less
                } else if vehicle_timetable_sorter(*b, *a) {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            });
        }

        let mut idx = 0i32;

        for w in vehs {
            let c = consist(w);
            c.set_lateness_counter(0);
            c.set_vehicle_flags(c.vehicle_flags().reset(VehicleFlag::TimetableStarted));
            /* Do multiplication, then division to reduce rounding errors. */
            // `TickCounter + int`: the `int` quotient converts to `uint64_t`.
            c.set_timetable_start(
                start_tick.wrapping_add((idx.wrapping_mul(total_duration) / num_vehs) as u64),
            );

            /* Unbunching data is no longer valid. */
            consist(v).reset_depot_unbunching();

            set_window_dirty(
                WindowClass::WC_VEHICLE_TIMETABLE,
                WindowNumber::from(w.index(s.newgrf())),
            );
            idx = idx.wrapping_add(1);
        }
    }
}

/// `CmdAutofillTimetable`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdAutofillTimetable {
    /// Vehicle index.
    pub(crate) veh: VehicleID,
    /// Enable or disable autofill.
    pub(crate) autofill: bool,
    /// Set to preserve waiting times in non-destructive mode.
    pub(crate) preserve_wait_time: bool,
}

/// `CmdAutofillTimetable`: start or stop filling the timetable automatically from the time
/// the vehicle actually takes to complete it. When starting to autofill the current times are
/// cleared and the timetable will start again from scratch.
pub(crate) fn cmd_autofill_timetable(
    s: &Leaves,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdAutofillTimetable,
) {
    let CmdAutofillTimetable {
        veh,
        autofill,
        preserve_wait_time,
    } = args;
    let v = vehicle_get_if_valid(veh, s).filter(|v| v.is_primary_vehicle());
    // `v->orders` is resolved once, in the lookup's own test.
    let (Some(v), Some(list)) = (v, v.and_then(order_list)) else {
        return crate::command_func::cmd_error(cost);
    };

    cost.ownership(s.commands(), v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    if flags.test(DoCommandFlag::Execute) {
        let c = consist(v);
        if autofill {
            /* Start autofilling the timetable, which clears the
             * "timetable has started" bit. Times are not cleared anymore, but are
             * overwritten when the order is reached now. */
            c.set_vehicle_flags(c.vehicle_flags().set(VehicleFlag::AutofillTimetable));
            c.set_vehicle_flags(c.vehicle_flags().reset(VehicleFlag::TimetableStarted));

            /* Overwrite waiting times only if they got longer */
            if preserve_wait_time {
                c.set_vehicle_flags(c.vehicle_flags().set(VehicleFlag::AutofillPreserveWaitTime));
            }

            c.set_timetable_start(0);
            c.set_lateness_counter(0);
        } else {
            c.set_vehicle_flags(c.vehicle_flags().reset(VehicleFlag::AutofillTimetable));
            c.set_vehicle_flags(
                c.vehicle_flags()
                    .reset(VehicleFlag::AutofillPreserveWaitTime),
            );
        }

        let mut v2 = list.get_first_shared_vehicle(s);
        while let Some(shared) = v2 {
            if shared != v {
                let c2 = consist(shared);
                /* Stop autofilling; only one vehicle at a time can perform autofill */
                c2.set_vehicle_flags(c2.vehicle_flags().reset(VehicleFlag::AutofillTimetable));
                c2.set_vehicle_flags(
                    c2.vehicle_flags()
                        .reset(VehicleFlag::AutofillPreserveWaitTime),
                );
            }
            set_window_dirty(
                WindowClass::WC_VEHICLE_TIMETABLE,
                WindowNumber::from(shared.index(s.newgrf())),
            );
            v2 = next_shared(shared, s);
        }
    }
}

/// `UpdateVehicleTimetable`: update the timetable for the vehicle. `travelling` says whether
/// we just travelled or waited at a station.
#[expect(clippy::too_many_lines, reason = "one function per original body")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's `Ticks` store"
)]
pub(crate) fn update_vehicle_timetable(v: VehicleRef, travelling: bool, s: &Leaves) {
    let c = consist(v);
    let time_taken = c.current_order_time();
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    c.set_current_order_time(0);

    if v.current_order().is_type(OrderType::OT_IMPLICIT) {
        return; // no timetabling of auto orders
    }

    if c.cur_real_order_index() >= num_orders(list) {
        return;
    }
    native_assert!(order_in(list, c.cur_real_order_index()).is_some());
    let real_current_order =
        deref_list(list, v).order(usize::from(c.cur_real_order_index().base()));

    let mut first_manual_order = VehicleOrderID::from_base(0);
    if let Some(list) = list {
        for index in 0..list.len() {
            if !list.order(index).view().is_type(OrderType::OT_IMPLICIT) {
                break;
            }
            first_manual_order =
                VehicleOrderID::from_base(first_manual_order.base().wrapping_add(1));
        }
    }

    let mut just_started = false;

    /* This vehicle is arriving at the first destination in the timetable. */
    if c.cur_real_order_index() == first_manual_order && travelling {
        /* If the start date hasn't been set, or it was set automatically when
         * the vehicle last arrived at the first destination, update it to the
         * current time. Otherwise set the late counter appropriately to when
         * the vehicle should have arrived. */
        just_started = !c.vehicle_flags().test(VehicleFlag::TimetableStarted);

        if c.timetable_start() != 0 {
            // `TickCounter - TickCounter` stored in `Ticks`.
            c.set_lateness_counter(
                (s.shared().tick_counter)().wrapping_sub(c.timetable_start()) as i32,
            );
            c.set_timetable_start(0);
        }

        c.set_vehicle_flags(c.vehicle_flags().set(VehicleFlag::TimetableStarted));
        set_window_dirty(
            WindowClass::WC_VEHICLE_TIMETABLE,
            WindowNumber::from(v.index(s.newgrf())),
        );
    }

    if !c.vehicle_flags().test(VehicleFlag::TimetableStarted) {
        return;
    }

    let autofilling = c.vehicle_flags().test(VehicleFlag::AutofillTimetable);
    let remeasure_wait_time = !real_current_order.view().is_wait_timetabled()
        || (autofilling
            && !c
                .vehicle_flags()
                .test(VehicleFlag::AutofillPreserveWaitTime));

    if travelling && remeasure_wait_time {
        /* We just finished travelling and want to remeasure the loading time,
         * so do not apply any restrictions for the loading to finish. */
        current_order(v).set_wait_time(0);
    }

    if just_started {
        return;
    }

    /* Before modifying waiting times, check whether we want to preserve bigger ones. */
    if !real_current_order.view().is_type(OrderType::OT_CONDITIONAL)
        && (travelling
            || time_taken > i32::from(real_current_order.view().wait_time())
            || remeasure_wait_time)
    {
        /* Round up to the smallest unit of time commonly shown in the GUI (seconds) to avoid confusion.
         * Players timetabling in Ticks can adjust later.
         * For trains/aircraft multiple movement cycles are done in one
         * tick. This makes it possible to leave the station and process
         * e.g. a depot order in the same tick, causing it to not fill
         * the timetable entry like is done for road vehicles/ships.
         * Thus always make sure at least one tick is used between the
         * processing of different orders when filling the timetable. */
        // `CeilDiv(std::max(time_taken, 1), TICKS_PER_SECOND) * TICKS_PER_SECOND` as `uint`,
        // passed to `ChangeTimetable`'s `uint16_t`.
        let time_to_set = (crate::math::ceil_div(time_taken.max(1) as u32, TICKS_PER_SECOND as u32)
            .wrapping_mul(TICKS_PER_SECOND as u32)) as u16;

        if travelling && (autofilling || !real_current_order.view().is_travel_timetabled()) {
            change_timetable(
                v,
                c.cur_real_order_index(),
                time_to_set,
                ModifyTimetableFlags::MTF_TRAVEL_TIME,
                autofilling,
                s,
            );
        } else if !travelling && (autofilling || !real_current_order.view().is_wait_timetabled()) {
            change_timetable(
                v,
                c.cur_real_order_index(),
                time_to_set,
                ModifyTimetableFlags::MTF_WAIT_TIME,
                autofilling,
                s,
            );
        }
    }

    if c.cur_real_order_index() == first_manual_order && travelling {
        /* If we just started we would have returned earlier and have not reached
         * this code. So obviously, we have completed our round: So turn autofill
         * off again. */
        c.set_vehicle_flags(c.vehicle_flags().reset(VehicleFlag::AutofillTimetable));
        c.set_vehicle_flags(
            c.vehicle_flags()
                .reset(VehicleFlag::AutofillPreserveWaitTime),
        );
    }

    if autofilling {
        return;
    }

    let timetabled = i32::from(if travelling {
        real_current_order.view().timetabled_travel()
    } else {
        real_current_order.view().timetabled_wait()
    });

    /* Vehicles will wait at stations if they arrive early even if they are not
     * timetabled to wait there, so make sure the lateness counter is updated
     * when this happens. */
    if timetabled == 0 && (travelling || c.lateness_counter() >= 0) {
        return;
    }

    c.set_lateness_counter(
        c.lateness_counter()
            .wrapping_sub(timetabled.wrapping_sub(time_taken)),
    );

    /* When we are more late than this timetabled bit takes we (somewhat expensively)
     * check how many ticks the (fully filled) timetable has. If a timetable cycle is
     * shorter than the amount of ticks we are late we reduce the lateness by the
     * length of a full cycle till lateness is less than the length of a timetable
     * cycle. When the timetable isn't fully filled the cycle will be Ticks::INVALID_TICKS. */
    if c.lateness_counter() > timetabled {
        let cycle = deref_list(list, v).get_timetable_total_duration();
        if cycle != INVALID_TICKS && c.lateness_counter() > cycle {
            c.set_lateness_counter(c.lateness_counter() % cycle);
        }
    }

    let mut u = first_shared_in(list, v, s);
    while let Some(shared) = u {
        set_window_dirty(
            WindowClass::WC_VEHICLE_TIMETABLE,
            WindowNumber::from(shared.index(s.newgrf())),
        );
        u = next_shared(shared, s);
    }
}

/// `OrderBackup::OrderBackup(v, user)`, the constructor of `ob`: create an order backup for
/// the given vehicle. `user` is the user that is requesting the backup.
#[expect(unsafe_code, reason = "assigns a live order backup vector")]
fn order_backup_construct(ob: OrderBackupRef, v: VehicleRef, user: u32, s: &Leaves) {
    ob.set_user(user);
    ob.set_tile(v.tile());
    ob.set_group(v.group_id());

    copy_consist_properties_to_backup(ob, v, s);
    // `v->orders` is resolved once: nothing below replaces the vehicle's list.
    let list = order_list(v);

    /* If we have shared orders, store the vehicle we share the order with. */
    if list.is_some_and(OrderListRef::is_shared) {
        let first = first_shared_in(list, v, s);
        let clone = if first == Some(v) {
            next_shared(v, s)
        } else {
            first
        };
        ob.set_clone(clone);
    } else {
        /* Else copy the orders */
        let span = list;
        // SAFETY: The backup's live vector and the vehicle's distinct live orders.
        unsafe {
            (*ob.vector()).assign(
                span.map_or(ptr::null(), |list| list.data().cast_const()),
                span.map_or(0, OrderListRef::len),
            );
        }
    }
}

/// `ob->CopyConsistPropertiesFrom(v)`: copy properties of other `BaseConsist`.
#[expect(unsafe_code, reason = "reads the live vehicle's name")]
fn copy_consist_properties_to_backup(ob: OrderBackupRef, v: VehicleRef, s: &Leaves) {
    // SAFETY: The live vehicle's name, which nothing changes before the copy ends.
    ob.set_name(unsafe { (s.vehicle_transactions().name)(v.shell().cast()).bytes() });
    ob.consist().copy_consist_properties_from(consist(v));
}

/// `v->CopyConsistPropertiesFrom(ob)`: copy properties of other `BaseConsist`.
fn copy_consist_properties_from_backup(v: VehicleRef, ob: OrderBackupRef, s: &Leaves) {
    (s.vehicle_transactions().set_name)(v.shell().cast(), ob.name());
    consist(v).copy_consist_properties_from(ob.consist());
}

/// `OrderBackup::DoRestore`: restore the data of this order to the given vehicle.
#[expect(
    unsafe_code,
    reason = "moves orders into a new list and tests the backup's name"
)]
fn order_backup_do_restore(ob: OrderBackupRef, v: VehicleRef, s: &Leaves) {
    /* If we had shared orders, recover that */
    if let Some(clone) = ob.clone_vehicle() {
        crate::command::command_do_discard(
            s.shared(),
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            |out, flags| {
                cmd_clone_order(
                    s,
                    out,
                    flags,
                    CmdCloneOrder {
                        action: CloneOptions::CO_SHARE,
                        veh_dst: v.index(s.newgrf()),
                        veh_src: clone.index(s.newgrf()),
                    },
                );
            },
        );
    } else if ob.orders().len() != 0 && (s.list_can_allocate_item)() != 0 {
        let list = new_order_list(
            v,
            // SAFETY: The new list's live vector and the backup's distinct live vector.
            |list| unsafe { (*list.vector()).take(ob.vector()) },
            s,
        );
        set_order_list(v, Some(list));
        /* Make sure buoys/oil rigs are updated in the station list. */
        invalidate_window_classes_data(WindowClass::WC_STATION_LIST, 0, false);
    }

    /* Remove backed up name if it's no longer unique. */
    // SAFETY: The process-lifetime table and the live backup's name, which stays unchanged
    // through the call.
    if !unsafe { crate::vehicle_transactions::unique_name(s.vehicle_transactions(), ob.name()) } {
        ob.set_name(&[]);
    }

    copy_consist_properties_from_backup(v, ob, s);

    /* Make sure orders are in range */
    update_real_order_index(v);
    let c = consist(v);
    if c.cur_implicit_order_index() >= get_num_orders(v) {
        c.set_cur_implicit_order_index(c.cur_real_order_index());
    }

    /* Restore vehicle group */
    let group = ob.group();
    let groups = s.maintenance_groups();
    let id = v.index(s.newgrf());
    crate::command::command_do_discard(
        s.shared(),
        DoCommandFlags::from_element(DoCommandFlag::Execute),
        |out, flags| {
            crate::fleet::cmd_add_vehicle_group(
                groups,
                out,
                flags,
                crate::fleet::CmdAddVehicleGroup {
                    group_id: group,
                    veh_id: id,
                    add_shared: false,
                    vli: VehicleListIdentifier::default(),
                },
            );
        },
    );
}

/// `OrderBackup::Backup`: create an order backup for the given vehicle. `user` is the user
/// that is requesting the backup. Will automatically remove any previous backups of this
/// user.
///
/// The pool's exhaustion is fatal, as `new OrderBackup(v, user)` makes it; `CanAllocateItem`
/// is tested first.
#[expect(unsafe_code, reason = "allocates and initialises a pool item")]
pub(crate) fn order_backup_backup(v: VehicleRef, user: u32, s: &Leaves) {
    /* Don't use reset as that broadcasts over the network to reset the variable,
     * which is what we are doing at the moment. */
    for ob in iterate_order_backups() {
        if ob.user() == user {
            ob.delete();
        }
    }
    if order_backup_can_allocate_item() {
        let pool = order_backup_pool();
        // SAFETY: The module's contract; the allocation is the pool's, of a backup's size, and
        // `set_index` stored its slot. The record is written before it is bound.
        let ob = unsafe {
            let Ok(item) = PoolCore::allocate(pool, size_of::<OrderBackup>()) else {
                crate::error_func::fatal_error(s.shared(), "BackupOrder: no more free items");
            };
            let ob = item.cast::<OrderBackup>();
            let index = (&raw const (*ob).index).read();
            ob.write(OrderBackup::new(index));
            PoolCore::bind_record(pool, index.index(), item);
            OrderBackupRef {
                ob,
                slot: index.index(),
            }
        };
        order_backup_construct(ob, v, user, s);
    }
}

/// `OrderBackup::Restore`: restore the data of this order to the given vehicle. `user` is the
/// user that built the vehicle, thus wants to restore. After restoration the backup will
/// automatically be removed.
pub(crate) fn order_backup_restore(v: VehicleRef, user: u32, s: &Leaves) {
    for ob in iterate_order_backups() {
        if v.tile() != ob.tile() || ob.user() != user {
            continue;
        }

        order_backup_do_restore(ob, v, s);
        ob.delete();
    }
}

/// `OrderBackup::ResetOfUser`: reset an `OrderBackup` given a tile and user. Must not be
/// used from the GUI!
pub(crate) fn order_backup_reset_of_user(tile: TileIndex, user: u32) {
    for ob in iterate_order_backups() {
        if ob.user() == user && (ob.tile() == tile || tile == TileIndex::INVALID_TILE) {
            ob.delete();
        }
    }
}

/// `CmdClearOrderBackup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdClearOrderBackup {
    /// Tile related to the to-be-cleared `OrderBackup`.
    pub(crate) tile: TileIndex,
    /// User that had the `OrderBackup`.
    pub(crate) user_id: ClientID,
}

/// `CmdClearOrderBackup`: clear an `OrderBackup`.
pub(crate) fn cmd_clear_order_backup(
    _s: &Leaves,
    _cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdClearOrderBackup,
) {
    let CmdClearOrderBackup { tile, user_id } = args;
    /* No need to check anything. If the tile or user don't exist we just ignore it. */
    if flags.test(DoCommandFlag::Execute) {
        order_backup_reset_of_user(
            if tile == TileIndex::from_base(0) {
                TileIndex::INVALID_TILE
            } else {
                tile
            },
            user_id.to_underlying(),
        );
    }
}

/// `OrderBackup::ResetUser`: reset an user's `OrderBackup` if needed. `_network_server`;
/// must not be used from a command.
pub(crate) fn order_backup_reset_user(user: u32, s: &'static Leaves) {
    native_assert!(s.network_server());

    for ob in iterate_order_backups() {
        /* If it's not a backup of us, ignore it. */
        if ob.user() != user {
            continue;
        }

        crate::command_post::clear_order_backup(
            s,
            TileIndex::from_base(0),
            ClientID::from_underlying(user),
        );
        return;
    }
}

/// `OrderBackup::Reset`: reset the `OrderBackup`s from GUI/game logic. `t` is the tile of the
/// order backup; `from_gui` says whether the call came from the GUI, i.e. whether it must be
/// synced over the network.
#[expect(unsafe_code, reason = "reads the process-lifetime network table")]
pub(crate) fn order_backup_reset(t: TileIndex, from_gui: bool, s: &Leaves) {
    /* The user has CLIENT_ID_SERVER as default when network play is not active,
     * but compiled it. A network client has its own variable for the unique
     * client/user identifier. Finally if networking isn't compiled in the
     * default is just plain and simple: 0. */
    let user = if s.networking() && !s.network_server() {
        // SAFETY: The session table names the process-lifetime network frame table.
        let network = unsafe { &*((s.shared().command_post)().session)().network };
        crate::network_client::own_client_id(network.client).to_underlying()
    } else {
        ClientID::CLIENT_ID_SERVER.to_underlying()
    };

    for ob in iterate_order_backups() {
        /* If this is a GUI action, and it's not a backup of us, ignore it. */
        if from_gui && ob.user() != user {
            continue;
        }
        /* If it's not for our chosen tile either, ignore it. */
        if t != TileIndex::INVALID_TILE && t != ob.tile() {
            continue;
        }

        if from_gui {
            /* We need to circumvent the "prevention" from this command being executed
             * while the game is paused, so use the internal method. Nor do we want
             * this command to get its cost estimated when shift is pressed. */
            crate::command_post::clear_order_backup_unsafe(
                s,
                ob.tile(),
                ClientID::from_underlying(user),
            );
        } else {
            /* The command came from the game logic, i.e. the clearing of a tile.
             * In that case we have no need to actually sync this, just do it. */
            ob.delete();
        }
    }
}

/// `OrderBackup::ClearGroup`: clear the group of all backups having this group ID.
pub(crate) fn order_backup_clear_group(group: GroupID) {
    for ob in iterate_order_backups() {
        if ob.group() == group {
            ob.set_group(GroupID::DEFAULT_GROUP);
        }
    }
}

/// `OrderBackup::ClearVehicle`: clear/update the (clone) vehicle from an order backup. If it
/// is not possible to set another vehicle as clone "example", then this backed up order will
/// be removed.
pub(crate) fn order_backup_clear_vehicle(v: VehicleRef, s: &Leaves) {
    for ob in iterate_order_backups() {
        if ob.clone_vehicle() == Some(v) {
            /* Get another item in the shared list. */
            let first = first_shared(v, s);
            let clone = if first == Some(v) {
                next_shared(v, s)
            } else {
                first
            };
            ob.set_clone(clone);
            /* But if that isn't there, remove it. */
            if clone.is_none() {
                ob.delete();
            }
        }
    }
}

/// `OrderBackup::RemoveOrder`: removes an order from all vehicles. Triggers when, say, a
/// station is removed. `type` is the type of the order (`OT_GOTO_[STATION|DEPOT|WAYPOINT]`)
/// and `destination` a `StationID`, `DepotID` or `WaypointID`. `hangar` is only used for
/// airports in the destination: when false, remove airport and hangar orders; when true,
/// remove either airport or hangar order.
fn order_backup_remove_order(r#type: OrderType, destination: DestinationID, hangar: bool) {
    let airports = crate::newgrf_airport::runtime();
    for ob in iterate_order_backups() {
        for index in 0..ob.orders().len() {
            let order = ob.order(index);
            let mut ot = order.get_type();
            if ot == OrderType::OT_GOTO_DEPOT
                && order
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::NearestDepot)
            {
                continue;
            }
            if ot == OrderType::OT_GOTO_DEPOT
                && hangar
                && !crate::station_map::is_hangar_tile(ob.tile(), airports)
            {
                continue; // Not an aircraft? Can't have a hangar order.
            }
            if ot == OrderType::OT_IMPLICIT
                || (crate::station_map::is_hangar_tile(ob.tile(), airports)
                    && ot == OrderType::OT_GOTO_DEPOT
                    && !hangar)
            {
                ot = OrderType::OT_GOTO_STATION;
            }
            if ot == r#type && order.get_destination() == destination {
                /* Remove the order backup! If a station/depot gets removed, we can't/shouldn't restore those broken orders. */
                ob.delete();
                break;
            }
        }
    }
}

impl Leaves {
    /// The group table, for `Vehicle::group_id`.
    #[expect(unsafe_code, reason = "reads the process-lifetime group table")]
    fn maintenance_groups(&self) -> &'static crate::fleet::GroupServices {
        // SAFETY: The maintenance table names the process-lifetime group table.
        unsafe { &*self.maintenance().group }
    }
}

// The export shims of the C++ facades. Each converts the base integers C++ passes and calls
// the body; a vehicle crosses as its live record, an order as the address of a live order,
// a list or backup as its live shell, and a command's result as its live native
// `CommandCost`.

/// The order a facade passes by address.
#[expect(
    unsafe_code,
    reason = "wraps a live order pointer passed by the facade"
)]
fn order_arg<'a>(p: *const Order) -> OrderView<'a> {
    // SAFETY: Each facade passes the address of a live order.
    unsafe { OrderView::of(p) }
}

/// The order a facade writes by address.
#[expect(
    unsafe_code,
    reason = "wraps a live writable order pointer passed by the facade"
)]
fn order_mut(p: *mut Order) -> OrderRef {
    // SAFETY: Each facade passes the address of a live, writable order.
    unsafe { OrderRef::of(p) }
}

/// `Order::Free`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_free(p: *mut Order) {
    order_mut(p).free();
}
/// `Order::MakeGoToStation`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_station(p: *mut Order, destination: u16) {
    order_mut(p).make_go_to_station(StationID::from_base(destination));
}
/// `Order::MakeGoToDepot`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_depot(
    p: *mut Order,
    destination: u16,
    order: u8,
    non_stop_type: u8,
    action: u8,
    cargo: u8,
) {
    order_mut(p).make_go_to_depot(
        DestinationID::from_base(destination),
        OrderDepotTypeFlags::from_base(order),
        OrderNonStopFlags::from_base(non_stop_type),
        OrderDepotActionFlags::from_base(action),
        CargoType::from_base(cargo),
    );
}
/// `Order::MakeGoToWaypoint`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_waypoint(p: *mut Order, destination: u16) {
    order_mut(p).make_go_to_waypoint(StationID::from_base(destination));
}
/// `Order::MakeLoading`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_loading(p: *mut Order, ordered: u8) {
    order_mut(p).make_loading(ordered != 0);
}
/// `Order::MakeDummy`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_dummy(p: *mut Order) {
    order_mut(p).make_dummy();
}
/// `Order::MakeConditional`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_conditional(p: *mut Order, order: u8) {
    order_mut(p).make_conditional(VehicleOrderID::from_base(order));
}
/// `Order::MakeImplicit`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_implicit(p: *mut Order, destination: u16) {
    order_mut(p).make_implicit(StationID::from_base(destination));
}
/// `Order::SetRefit`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_refit(p: *mut Order, cargo: u8) {
    order_mut(p).set_refit(CargoType::from_base(cargo));
}
/// `Order::Equals`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_equals(p: *const Order, other: *const Order) -> u8 {
    u8::from(order_arg(p).equals(order_arg(other)))
}
/// `Order::AssignOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_assign(p: *mut Order, other: *const Order) {
    order_mut(p).assign_order(order_arg(other));
}
/// `Order::GetLocation`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_location(
    p: *const Order,
    v: VehicleRef,
    airport: u8,
    s: &'static Leaves,
) -> u32 {
    get_location(order_arg(p), v, airport != 0, s).base()
}
/// `GetOrderDistance`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_distance(
    prev: u8,
    cur: u8,
    v: VehicleRef,
    conditional_depth: i32,
    s: &'static Leaves,
) -> u32 {
    get_order_distance(
        VehicleOrderID::from_base(prev),
        VehicleOrderID::from_base(cur),
        v,
        order_list(v),
        conditional_depth,
        s,
    )
}

/// `OrderList::Initialize`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_init(list: *mut OrderList, v: VehicleRef, s: &'static Leaves) {
    OrderListRef::of(list).initialize(v, s);
}
/// `OrderList::FreeChain`, which deletes the list unless `keep_orderlist` is set.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_free(
    list: *mut OrderList,
    keep_orderlist: u8,
    s: &'static Leaves,
) {
    OrderListRef::of(list).free_chain(keep_orderlist != 0, s);
}
/// `OrderList::GetNextStoppingStation`, appending to the C++ vector `next_station`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_stopping(
    list: *mut OrderList,
    next_station: *mut c_void,
    v: VehicleRef,
    first: u8,
    hops: u32,
    s: &'static Leaves,
) {
    OrderListRef::of(list).get_next_stopping_station(
        // SAFETY: The facade's live output vector.
        &mut |station| unsafe { (s.append_station)(next_station, station.base()) },
        v,
        VehicleOrderID::from_base(first),
        hops,
    );
}
/// `OrderList::InsertOrderAt`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_insert(
    list: *mut OrderList,
    order: *const Order,
    index: u8,
    s: &'static Leaves,
) {
    OrderListRef::of(list).insert_order_at(
        order_arg(order).copied(),
        VehicleOrderID::from_base(index),
        s,
    );
}
/// `OrderList::IsCompleteTimetable`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_complete(list: *mut OrderList) -> u8 {
    u8::from(OrderListRef::of(list).is_complete_timetable())
}

/// `Vehicle::AddToShared`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_add_shared(
    v: VehicleRef,
    shared_chain: VehicleRef,
    s: &'static Leaves,
) {
    add_to_shared(v, shared_chain, s);
}
/// `Vehicle::DeleteUnreachedImplicitOrders`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_delete_implicit(v: VehicleRef, s: &'static Leaves) {
    delete_unreached_implicit_orders(v, s);
}
/// `Vehicle::LeaveUnbunchingDepot`, for the orders console's direct call of the Rust body.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_leave_unbunching(v: *mut OpenTTDVehicleShell, s: &'static Leaves) {
    leave_unbunching_depot(record(v, s), s);
}
/// `Vehicle::IsWaitingForUnbunching`, after the facade's `assert(this->IsInDepot())`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_wait_unbunching(v: VehicleRef, s: &'static Leaves) -> u8 {
    u8::from(is_waiting_for_unbunching(v, s))
}
/// `Vehicle::IncrementImplicitOrderIndex`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_increment_implicit(v: VehicleRef, s: &'static Leaves) {
    increment_implicit_order_index(v, s);
}
/// `Vehicle::IncrementRealOrderIndex`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_increment_real(v: VehicleRef, s: &'static Leaves) {
    increment_real_order_index(v, s);
}
/// `Vehicle::UpdateRealOrderIndex`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_real(v: VehicleRef) {
    update_real_order_index(v);
}
/// `InsertOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_insert_order(
    v: VehicleRef,
    new_o: *const Order,
    sel_ord: u8,
    s: &'static Leaves,
) {
    insert_order(
        v,
        order_arg(new_o).copied(),
        VehicleOrderID::from_base(sel_ord),
        s,
    );
}
/// `DeleteVehicleOrders`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_delete_vehicle_orders(
    v: VehicleRef,
    keep_orderlist: u8,
    reset_order_indices: u8,
    s: &'static Leaves,
) {
    delete_vehicle_orders(v, keep_orderlist != 0, reset_order_indices != 0, s);
}
/// `ProcessOrders`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_process_orders(v: VehicleRef, s: &'static Leaves) -> u8 {
    u8::from(process_orders(v, s))
}
/// `RemoveOrderFromAllVehicles`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_remove_destination(
    r#type: u8,
    destination: u16,
    hangar: u8,
    s: &'static Leaves,
) {
    remove_order_from_all_vehicles(
        OrderType::from_underlying(r#type),
        DestinationID::from_base(destination),
        hangar != 0,
        s,
    );
}

/// `CmdInsertOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_insert(
    flags: u16,
    veh: u32,
    sel_ord: u8,
    new_order: *const Order,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_insert_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdInsertOrder {
            veh: VehicleID::from_base(veh),
            sel_ord: VehicleOrderID::from_base(sel_ord),
            new_order: order_arg(new_order),
        },
    );
}
/// `CmdDeleteOrder`.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_delete(
    flags: u16,
    veh_id: u32,
    sel_ord: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_delete_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdDeleteOrder {
            veh_id: VehicleID::from_base(veh_id),
            sel_ord: VehicleOrderID::from_base(sel_ord),
        },
    );
}
/// `CmdSkipToOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_skip(
    flags: u16,
    veh_id: u32,
    sel_ord: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_skip_to_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdSkipToOrder {
            veh_id: VehicleID::from_base(veh_id),
            sel_ord: VehicleOrderID::from_base(sel_ord),
        },
    );
}
/// `CmdMoveOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_move(
    flags: u16,
    veh: u32,
    moving_order: u8,
    target_order: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_move_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdMoveOrder {
            veh: VehicleID::from_base(veh),
            moving_order: VehicleOrderID::from_base(moving_order),
            target_order: VehicleOrderID::from_base(target_order),
        },
    );
}
/// `CmdModifyOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_modify(
    flags: u16,
    veh: u32,
    sel_ord: u8,
    mof: u8,
    data: u16,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_modify_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdModifyOrder {
            veh: VehicleID::from_base(veh),
            sel_ord: VehicleOrderID::from_base(sel_ord),
            mof: ModifyOrderFlags::from_underlying(mof),
            data,
        },
    );
}
/// `CmdCloneOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_clone(
    flags: u16,
    action: u8,
    veh_dst: u32,
    veh_src: u32,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_clone_order(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdCloneOrder {
            action: CloneOptions::from_underlying(action),
            veh_dst: VehicleID::from_base(veh_dst),
            veh_src: VehicleID::from_base(veh_src),
        },
    );
}
/// `CmdOrderRefit`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_refit(
    flags: u16,
    veh: u32,
    order_number: u8,
    cargo: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_order_refit(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdOrderRefit {
            veh: VehicleID::from_base(veh),
            order_number: VehicleOrderID::from_base(order_number),
            cargo: CargoType::from_base(cargo),
        },
    );
}
/// `CmdClearOrderBackup`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_command_clear_backup(
    flags: u16,
    tile: u32,
    user_id: u32,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_clear_order_backup(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdClearOrderBackup {
            tile: TileIndex::from_base(tile),
            user_id: ClientID::from_underlying(user_id),
        },
    );
}
/// `CmdChangeTimetable`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_timetable_change(
    flags: u16,
    veh: u32,
    order_number: u8,
    mtf: u8,
    data: u16,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_change_timetable(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdChangeTimetable {
            veh: VehicleID::from_base(veh),
            order_number: VehicleOrderID::from_base(order_number),
            mtf: ModifyTimetableFlags::from_underlying(mtf),
            data,
        },
    );
}
/// `CmdBulkChangeTimetable`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_timetable_bulk(
    flags: u16,
    veh: u32,
    mtf: u8,
    data: u16,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_bulk_change_timetable(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdBulkChangeTimetable {
            veh: VehicleID::from_base(veh),
            mtf: ModifyTimetableFlags::from_underlying(mtf),
            data,
        },
    );
}
/// `CmdSetVehicleOnTime`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_timetable_on_time(
    flags: u16,
    veh: u32,
    apply_to_group: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_set_vehicle_on_time(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdSetVehicleOnTime {
            veh: VehicleID::from_base(veh),
            apply_to_group: apply_to_group != 0,
        },
    );
}
/// `CmdSetTimetableStart`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_timetable_start(
    flags: u16,
    veh_id: u32,
    timetable_all: u8,
    start_tick: u64,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_set_timetable_start(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdSetTimetableStart {
            veh_id: VehicleID::from_base(veh_id),
            timetable_all: timetable_all != 0,
            start_tick,
        },
    );
}
/// `CmdAutofillTimetable`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_timetable_autofill(
    flags: u16,
    veh: u32,
    autofill: u8,
    preserve_wait_time: u8,
    out: *mut CommandCost,
    s: &'static Leaves,
) {
    cmd_autofill_timetable(
        s,
        s.cost(out),
        DoCommandFlags::from_base(flags),
        CmdAutofillTimetable {
            veh: VehicleID::from_base(veh),
            autofill: autofill != 0,
            preserve_wait_time: preserve_wait_time != 0,
        },
    );
}

/// `_order_backup_pool.CleanPool()`, for the C++ pool facade that `PoolBase::Clean` reaches.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_order_backup_pool_clean() {
    clean_order_backup_pool();
}
/// `OrderBackup::Backup`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_create(v: VehicleRef, user: u32, s: &'static Leaves) {
    order_backup_backup(v, user, s);
}
/// `OrderBackup::Restore`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_restore(v: VehicleRef, user: u32, s: &'static Leaves) {
    order_backup_restore(v, user, s);
}
/// `OrderBackup::ResetOfUser`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_clear_user(tile: u32, user: u32) {
    order_backup_reset_of_user(TileIndex::from_base(tile), user);
}
/// `OrderBackup::ResetUser`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_reset(user: u32, s: &'static Leaves) {
    order_backup_reset_user(user, s);
}
/// `OrderBackup::Reset`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_tile_clear(tile: u32, from_gui: u8, s: &'static Leaves) {
    order_backup_reset(TileIndex::from_base(tile), from_gui != 0, s);
}
/// `OrderBackup::ClearVehicle`, after the facade's `assert(v != nullptr)`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_backup_vehicle_clear(v: VehicleRef, s: &'static Leaves) {
    order_backup_clear_vehicle(v, s);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleOrderState" ["probe"] => VehicleOrders {
        current_order,
        orders,
        next_shared,
        previous_shared,
    };
}

#[cfg(test)]
pub(crate) mod tests;
