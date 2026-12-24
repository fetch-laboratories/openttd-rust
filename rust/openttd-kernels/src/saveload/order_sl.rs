/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `order_sl.cpp`: code handling saving and loading of orders. Holds the `BKOR`, `ORDR`
//! and `ORDL` chunks, the `orders` struct list of a list or backup, the old order pool the chunks and the
//! old loader stage orders in before they move into their lists, and the unpackers of the
//! oldest order formats.
//!
//! Each handler reaches the order list pool through the orders table the codec's services
//! name. A list's or backup's record is read and written only between codec calls or through
//! the addresses its tables hand the codec; no borrow of a record or of the old order pool
//! spans a codec call that can reach either.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condref,
    sle_condvar, sle_sstr, sle_var, sleg_condstructlist,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, SavegameType, Status, VarType,
    VarTypes, copy, corrupt, get_field_length, get_struct_list_length, iterate_array,
    set_array_index, set_struct_list_length, version_before, version_before_minor,
};
use crate::bitmath_func::gb;
use crate::game_state::GameState;
use crate::order_backup::OrderBackupID;
use crate::order_type::{
    DestinationID, OrderDepotActionFlag, OrderDepotActionFlags, OrderDepotTypeFlag,
    OrderDepotTypeFlags, OrderListID, OrderLoadType, OrderNonStopFlag, OrderNonStopFlags,
    OrderStopLocation, OrderType, OrderUnloadType,
};
use crate::orders::{
    Consist, Leaves, OldOrderSaveLoadItem, Order, OrderBackup, OrderList, OrderListRef, OrderRef,
    OrderVectorRef, allocate_order_backup_at, iterate_order_backups, native_storage,
    order_backup_vector,
};
use crate::pool::PoolId;
use crate::services::Services;
use crate::services_assert::native_assert;
use std::ffi::c_void;
use std::mem::offset_of;

/// The orders table the codec's services name.
#[expect(unsafe_code, reason = "reads the process-lifetime orders table")]
pub(super) fn orders(services: &OpenTTDSaveLoadServices) -> &'static Leaves {
    // SAFETY: Native code installs the process-lifetime orders table in the codec's
    // services before any save or load.
    unsafe { &*services.orders }
}

/// `std::vector<OldOrderSaveLoadItem>`: the original's process-wide old order pool, in
/// storage whose items the old loader reads as live native objects
/// ([`crate::orders::native_storage`]).
struct OldOrderPool {
    data: *mut OldOrderSaveLoadItem,
    length: usize,
    capacity: usize,
}

/// Temporary storage for conversion from old order pool.
static OLD_ORDER_SAVELOAD_POOL: GameState<OldOrderPool> = GameState::new(OldOrderPool {
    data: std::ptr::null_mut(),
    length: 0,
    capacity: 0,
});

/// `Order::ConvertFromOldSavegame`: converts this order from an old savegame's version; it
/// moves all bits to the new location. `savegame_type` is `_savegame_type`.
pub(crate) fn convert_from_old_savegame(
    order: OrderRef,
    s: &Services,
    savegame_type: SavegameType,
) {
    let settings = s.settings();
    let old_flags = order.view().flags();
    order.clear_flags();

    /* First handle non-stop - use value from savegame if possible, else use value from config file */
    let no_intermediate = OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate);
    order.set_non_stop_type(
        if settings.sg_new_nonstop()
            || (version_before(SaveLoadVersion::SLV_22)
                && savegame_type != SavegameType::SGT_TTO
                && savegame_type != SavegameType::SGT_TTD
                && settings.new_nonstop())
        {
            /* OFB_NON_STOP */
            if old_flags & 8 != 0 {
                no_intermediate.with(OrderNonStopFlags::from_element(
                    OrderNonStopFlag::NoDestination,
                ))
            } else {
                no_intermediate
            }
        } else if old_flags & 8 != 0 {
            no_intermediate
        } else {
            OrderNonStopFlags::EMPTY
        },
    );

    match order.view().get_type() {
        /* Only a few types need the other savegame conversions. */
        OrderType::OT_GOTO_DEPOT | OrderType::OT_GOTO_STATION | OrderType::OT_LOADING => {}
        _ => return,
    }

    if order.view().get_type() == OrderType::OT_GOTO_DEPOT {
        /* Then the depot action flags */
        let mut action_flags = OrderDepotActionFlags::EMPTY;
        if old_flags & 6 == 4 {
            action_flags = action_flags.set(OrderDepotActionFlag::Halt);
        }
        order.set_depot_action_type(action_flags);

        /* Finally fix the depot type flags */
        let mut type_flags = OrderDepotTypeFlags::EMPTY;
        if old_flags & 6 == 6 {
            type_flags = type_flags.set(OrderDepotTypeFlag::Service);
        }
        if old_flags & 2 != 0 {
            type_flags = type_flags.set(OrderDepotTypeFlag::PartOfOrders);
        }
        order.set_depot_order_type(type_flags);
    } else {
        /* Then the load flags */
        order.set_load_type(if old_flags & 2 != 0 {
            // OFB_UNLOAD
            OrderLoadType::NoLoad
        } else if old_flags & 4 == 0 {
            // !OFB_FULL_LOAD
            OrderLoadType::LoadIfPossible
        } else if settings.sg_full_load_any() || version_before(SaveLoadVersion::SLV_22) {
            /* old OTTD versions stored full_load_any in config file - assume it was enabled when loading */
            OrderLoadType::FullLoadAny
        } else {
            OrderLoadType::FullLoad
        });

        if order.view().is_type(OrderType::OT_GOTO_STATION) {
            order.set_stop_location(OrderStopLocation::FarEnd);
        }

        /* Finally fix the unload flags */
        order.set_unload_type(if old_flags & 1 != 0 {
            // OFB_TRANSFER
            OrderUnloadType::Transfer
        } else if old_flags & 2 != 0 {
            // OFB_UNLOAD
            OrderUnloadType::Unload
        } else {
            OrderUnloadType::UnloadIfPossible
        });
    }
}

/// `ClearOldOrders`: clear all old orders.
#[expect(unsafe_code, reason = "replaces the process-wide old order pool")]
pub(crate) fn clear_old_orders() {
    // SAFETY: The game-state mutex serializes the process-wide old order pool, and no
    // address of an old order outlives the load that staged it.
    unsafe {
        let pool = &mut *OLD_ORDER_SAVELOAD_POOL.get();
        native_storage::free(pool.data);
        pool.data = std::ptr::null_mut();
        pool.length = 0;
        pool.capacity = 0;
    }
}

/// `GetOldOrder`: get a pointer to an old order with the given reference index (one-based),
/// or null if `ref_index` is 0. The address stays valid until the next allocation or clear.
#[expect(unsafe_code, reason = "addresses the process-wide old order pool")]
pub(crate) fn get_old_order(ref_index: usize) -> *mut OldOrderSaveLoadItem {
    if ref_index == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: As `clear_old_orders`; one read of the pool's length and buffer.
    let pool = unsafe { &*OLD_ORDER_SAVELOAD_POOL.get() };
    native_assert!(ref_index <= pool.length);
    // Past a disabled assertion the original indexes past the end; so does the address.
    pool.data.wrapping_add(ref_index - 1)
}

/// `AllocateOldOrder`: allocate an old order with the given pool index (zero-based). The
/// address stays valid until the next allocation or clear.
#[expect(unsafe_code, reason = "grows the process-wide old order pool")]
pub(crate) fn allocate_old_order(pool_index: usize) -> *mut OldOrderSaveLoadItem {
    native_assert!(pool_index < u32::MAX as usize);
    // SAFETY: As `clear_old_orders`.
    let pool = unsafe { &mut *OLD_ORDER_SAVELOAD_POOL.get() };
    if pool.length <= pool_index {
        // `resize`, with the standard library's growth.
        let required = pool_index + 1;
        if required > pool.capacity {
            let capacity = required.max(pool.length + pool.length.max(1));
            // SAFETY: The pool's own allocation; no old order address outlives a growth.
            pool.data = unsafe { native_storage::reallocate(pool.data, capacity) };
            pool.capacity = capacity;
        }
        for index in pool.length..required {
            let item = OldOrderSaveLoadItem {
                index: 0,
                next: 0,
                order: Order::default(),
            };
            // SAFETY: `index` is below the capacity.
            unsafe { pool.data.add(index).write(item) };
        }
        pool.length = required;
    }
    pool.data.wrapping_add(pool_index)
}

/// `UnpackVersion4Order`: unpacks a order from savegames with version 4 and lower.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's GB to uint8_t"
)]
fn unpack_version4_order(packed: u16) -> Order {
    Order::new(
        gb(u32::from(packed), 0, 4) as u8,
        gb(u32::from(packed), 4, 4) as u8,
        DestinationID::from_base(gb(u32::from(packed), 8, 8) as u16),
    )
}

/// `UnpackOldOrder`: unpacks a order from savegames made with TTD(Patch).
pub(crate) fn unpack_old_order(packed: u16) -> Order {
    let mut order = unpack_version4_order(packed);

    /*
     * Sanity check
     * TTD stores invalid orders as OT_NOTHING with non-zero flags/station
     */
    if order.view().is_type(OrderType::OT_NOTHING) && packed != 0 {
        order.edit().make_dummy();
    }

    order
}

/// `GetOrderDescription`: the description of an old order, over [`OldOrderSaveLoadItem`].
static ORDER_DESC: [SaveLoad; 9] = {
    const ORDER: usize = offset_of!(OldOrderSaveLoadItem, order);
    const NEXT: usize = offset_of!(OldOrderSaveLoadItem, next);
    [
        sle_var(
            b"type",
            ORDER + offset_of!(Order, r#type),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"flags",
            ORDER + offset_of!(Order, flags),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"dest",
            ORDER + offset_of!(Order, dest),
            VarTypes::SLE_UINT16,
        ),
        sle_condvar(
            b"next",
            NEXT,
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_69,
        ),
        sle_condvar(
            b"next",
            NEXT,
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_69,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"refit_cargo",
            ORDER + offset_of!(Order, refit_cargo),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_36,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"wait_time",
            ORDER + offset_of!(Order, wait_time),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_67,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"travel_time",
            ORDER + offset_of!(Order, travel_time),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_67,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"max_speed",
            ORDER + offset_of!(Order, max_speed),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_172,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
};

/// `_order_sl_compat`: original field order for `_order_desc`.
static ORDER_SL_COMPAT: [SaveLoadCompat; 10] = [
    slc_var(b"type"),
    slc_var(b"flags"),
    slc_var(b"dest"),
    slc_var(b"next"),
    slc_var(b"refit_cargo"),
    slc_null(1, SaveLoadVersion::SLV_36, SaveLoadVersion::SLV_182),
    slc_var(b"wait_time"),
    slc_var(b"travel_time"),
    slc_var(b"max_speed"),
    slc_null(10, SaveLoadVersion::SLV_5, SaveLoadVersion::SLV_36),
];

/// `ORDRChunkHandler`: the old order pool, read only.
pub(crate) struct Ordr;
pub(crate) static ORDR: Ordr = Ordr;

impl RustChunkHandler for Ordr {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ORDR")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's GB to uint8_t"
    )]
    #[expect(
        unsafe_code,
        reason = "copies into local arrays and writes the staged old orders"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        if version_before_minor(SaveLoadVersion::SLV_5, 2) {
            /* Version older than 5.2 did not have a ->next pointer. Convert them
             * (in the old days, the orderlist was 5000 items big) */
            let len = get_field_length();

            if version_before(SaveLoadVersion::SLV_5) {
                /* Pre-version 5 had another layout for orders
                 * (uint16_t instead of uint32_t) */
                let len = len / size_of::<u16>();
                let mut orders = vec![0u16; len];

                // SAFETY: `orders` holds `len` values of `SLE_VAR_U16`.
                unsafe {
                    copy(
                        services,
                        orders.as_mut_ptr().cast(),
                        len,
                        VarType::from(VarTypes::SLE_UINT16),
                    )?;
                }

                for (i, &packed) in orders.iter().enumerate() {
                    let item = allocate_old_order(i);
                    // SAFETY: The staged order the allocation returned; nothing else
                    // reaches the pool until the assignment returns.
                    unsafe {
                        (*item)
                            .order
                            .edit()
                            .assign_order(unpack_version4_order(packed).view());
                    }
                }
            } else if version_before_minor(SaveLoadVersion::SLV_5, 2) {
                let len = len / size_of::<u32>();
                let mut orders = vec![0u32; len];

                // SAFETY: `orders` holds `len` values of `SLE_VAR_U32`.
                unsafe {
                    copy(
                        services,
                        orders.as_mut_ptr().cast(),
                        len,
                        VarType::from(VarTypes::SLE_UINT32),
                    )?;
                }

                for (i, &packed) in orders.iter().enumerate() {
                    let item = allocate_old_order(i);
                    // SAFETY: As above.
                    unsafe {
                        (*item).order = Order::new(
                            gb(packed, 0, 8) as u8,
                            gb(packed, 8, 8) as u8,
                            DestinationID::from_base(gb(packed, 16, 16) as u16),
                        );
                    }
                }
            }

            /* Update all the next pointer. The orders were built like this:
             * While the order is valid, the previous order will get its next pointer set */
            // SAFETY: As `clear_old_orders`; one read of the length.
            let count = unsafe { (*OLD_ORDER_SAVELOAD_POOL.get()).length };
            let mut num: u32 = 1;
            for index in 0..count {
                let item = get_old_order(index + 1);
                // SAFETY: An item below the pool's length.
                let nothing = unsafe { (*item).order.view().is_type(OrderType::OT_NOTHING) };
                if !nothing && num > 1 {
                    let prev = get_old_order(num as usize - 1);
                    if !prev.is_null() {
                        // SAFETY: The previous item, below the pool's length.
                        unsafe { (*prev).next = num };
                    }
                }
                num = num.wrapping_add(1);
            }
        } else {
            let slt = sl_compat_table_header(services, &ORDER_DESC, &ORDER_SL_COMPAT)?;

            loop {
                let index = iterate_array(services)?;
                if index == -1 {
                    break;
                }
                // `SlIterateArray` returns a non-negative index.
                let item = allocate_old_order(index as usize);
                sl_object(services, item.cast(), &slt)?;
            }
        }
        Ok(())
    }
}

/// `SlOrders<T>`: the `orders` struct list of a `T`. Each instance has its own load
/// description, as each of the original's instantiations does.
pub(crate) struct SlOrders {
    load_description: LoadDescription,
    /// `container->orders` of the live record the codec passes.
    orders: fn(*mut c_void) -> OrderVectorRef,
}
/// `SlOrders<OrderList>`.
pub(crate) static SL_ORDERS: SlOrders = SlOrders {
    load_description: LoadDescription::new(),
    orders: |list| OrderListRef::of(list.cast()).orders(),
};
/// `SlOrders<OrderBackup>`.
pub(crate) static SL_BACKUP_ORDERS: SlOrders = SlOrders {
    load_description: LoadDescription::new(),
    orders: |ob| OrderVectorRef::of(order_backup_vector(ob.cast())),
};

/// `SlOrders::description`: the fields of one order.
static SL_ORDERS_DESC: [SaveLoad; 7] = [
    sle_var(b"type", offset_of!(Order, r#type), VarTypes::SLE_UINT8),
    sle_var(b"flags", offset_of!(Order, flags), VarTypes::SLE_UINT8),
    sle_var(b"dest", offset_of!(Order, dest), VarTypes::SLE_UINT16),
    sle_var(
        b"refit_cargo",
        offset_of!(Order, refit_cargo),
        VarTypes::SLE_UINT8,
    ),
    sle_var(
        b"wait_time",
        offset_of!(Order, wait_time),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"travel_time",
        offset_of!(Order, travel_time),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"max_speed",
        offset_of!(Order, max_speed),
        VarTypes::SLE_UINT16,
    ),
];

impl StructHandler for SlOrders {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let orders = (self.orders)(object);
        set_struct_list_length(services, orders.len());
        for index in 0..orders.len() {
            sl_object(
                services,
                orders.order_address(index).cast(),
                self.description(),
            )?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let orders = (self.orders)(object);
        let mut count = get_struct_list_length(services, u32::MAX as usize)?;
        orders.reserve(count);
        while count > 0 {
            count -= 1;
            /* Growth returns before SlObject can fail; the orders loaded so far stay,
             * as the original's emplace before loading keeps them. */
            let order = orders.emplace_back();
            sl_object(services, order.cast(), self.load_description.get())?;
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_ORDERS_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &[]
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// Append the staged orders along `old_order_index` and each `next` to `orders`.
///
/// The original collects the chain in a vector it then moves into the list or backup, whose
/// orders are empty before `SLV_ORDERS_OWNED_BY_ORDERLIST`; appending to them directly makes
/// the same allocation.
#[expect(unsafe_code, reason = "reads the staged old orders")]
fn collect_old_orders(old_order_index: u32, orders: OrderVectorRef) {
    let mut old_order = get_old_order(old_order_index as usize);
    while !old_order.is_null() {
        // SAFETY: A staged order; nothing reaches the old order pool during the walk.
        let (order, next) = unsafe { ((*old_order).order, (*old_order).next) };
        orders.push_back(order);
        old_order = get_old_order(next as usize);
    }
}

/// `GetOrderBackupDescription`: the description of an order backup.
static ORDER_BACKUP_DESC: [SaveLoad; 18] = {
    const CONSIST: usize = offset_of!(OrderBackup, consist);
    const SERVICE_INTERVAL: usize = CONSIST + offset_of!(Consist, service_interval);
    const TIMETABLE_START: usize = CONSIST + offset_of!(Consist, timetable_start);
    const VEHICLE_FLAGS: usize = CONSIST + offset_of!(Consist, vehicle_flags);
    const OLD_ORDER_INDEX: usize = offset_of!(OrderBackup, old_order_index);
    const MIN: SaveLoadVersion = SaveLoadVersion::SL_MIN_VERSION;
    const MAX: SaveLoadVersion = SaveLoadVersion::SL_MAX_VERSION;
    [
        sle_var(b"user", offset_of!(OrderBackup, user), VarTypes::SLE_UINT32),
        sle_var(b"tile", offset_of!(OrderBackup, tile), VarTypes::SLE_UINT32),
        sle_var(
            b"group",
            offset_of!(OrderBackup, group),
            VarTypes::SLE_UINT16,
        ),
        sle_condvar(
            b"service_interval",
            SERVICE_INTERVAL,
            VarTypes::SLE_FILE_U32.or(VarTypes::SLE_VAR_U16),
            MIN,
            SaveLoadVersion::SLV_192,
        ),
        sle_condvar(
            b"service_interval",
            SERVICE_INTERVAL,
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_192,
            MAX,
        ),
        sle_sstr(b"name", offset_of!(OrderBackup, name), VarTypes::SLE_STR),
        sle_condref(
            b"clone",
            offset_of!(OrderBackup, clone),
            SLRefType::REF_VEHICLE,
            SaveLoadVersion::SLV_192,
            MAX,
        ),
        sle_var(
            b"cur_real_order_index",
            CONSIST + offset_of!(Consist, cur_real_order_index),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"cur_implicit_order_index",
            CONSIST + offset_of!(Consist, cur_implicit_order_index),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_176,
            MAX,
        ),
        sle_condvar(
            b"current_order_time",
            CONSIST + offset_of!(Consist, current_order_time),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_176,
            MAX,
        ),
        sle_condvar(
            b"lateness_counter",
            CONSIST + offset_of!(Consist, lateness_counter),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_176,
            MAX,
        ),
        sle_condvar(
            b"timetable_start",
            TIMETABLE_START,
            VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_U64),
            SaveLoadVersion::SLV_176,
            SaveLoadVersion::SLV_TIMETABLE_START_TICKS_FIX,
        ),
        sle_condvar(
            b"timetable_start",
            TIMETABLE_START,
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_TIMETABLE_START_TICKS_FIX,
            MAX,
        ),
        sle_condvar(
            b"vehicle_flags",
            VEHICLE_FLAGS,
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            SaveLoadVersion::SLV_176,
            SaveLoadVersion::SLV_180,
        ),
        sle_condvar(
            b"vehicle_flags",
            VEHICLE_FLAGS,
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_180,
            MAX,
        ),
        sle_condvar(
            b"orders",
            OLD_ORDER_INDEX,
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            MIN,
            SaveLoadVersion::SLV_69,
        ),
        sle_condvar(
            b"orders",
            OLD_ORDER_INDEX,
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_69,
            SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST,
        ),
        sleg_condstructlist(
            b"orders",
            &SL_BACKUP_ORDERS,
            SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST,
            MAX,
        ),
    ]
};

/// `_order_backup_sl_compat`: original field order for `_order_backup_desc`.
static ORDER_BACKUP_SL_COMPAT: [SaveLoadCompat; 14] = [
    slc_var(b"user"),
    slc_var(b"tile"),
    slc_var(b"group"),
    slc_var(b"service_interval"),
    slc_var(b"name"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_192),
    slc_var(b"clone"),
    slc_var(b"cur_real_order_index"),
    slc_var(b"cur_implicit_order_index"),
    slc_var(b"current_order_time"),
    slc_var(b"lateness_counter"),
    slc_var(b"timetable_start"),
    slc_var(b"vehicle_flags"),
    slc_var(b"orders"),
];

/// `BKORChunkHandler`: the order backups.
pub(crate) struct Bkor;
pub(crate) static BKOR: Bkor = Bkor;

impl RustChunkHandler for Bkor {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"BKOR")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ORDER_BACKUP_DESC)?;

        /* We only save this when we're a network server
         * as we want this information on our clients. For
         * normal games this information isn't needed. */
        let orders = orders(services);
        if !orders.networking() || !orders.network_server() {
            return Ok(());
        }

        for ob in iterate_order_backups() {
            // The item's `index` member, which is 0 in a loaded backup, not its slot.
            set_array_index(u32::from(ob.index().base()));
            sl_object(services, ob.as_ptr().cast(), &ORDER_BACKUP_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`OrderBackupID(index)` narrows the int index to its uint8_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ORDER_BACKUP_DESC, &ORDER_BACKUP_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            /* set num_orders to 0 so it's a valid OrderList */
            let id = OrderBackupID::from_base(index as u8);
            let ob = allocate_order_backup_at(id).map_err(corrupt)?;
            sl_object(services, ob.as_ptr().cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let migrate_orders = version_before(SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST);

        for ob in iterate_order_backups() {
            sl_object(services, ob.as_ptr().cast(), &ORDER_BACKUP_DESC)?;

            if migrate_orders {
                collect_old_orders(ob.old_order_index(), ob.orders());
            }
        }
        Ok(())
    }
}

/// `GetOrderListDescription`: the description of an order list's record.
static ORDERLIST_DESC: [SaveLoad; 3] = [
    sle_condvar(
        b"first",
        offset_of!(OrderList, old_order_index),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_69,
    ),
    sle_condvar(
        b"first",
        offset_of!(OrderList, old_order_index),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_69,
        SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST,
    ),
    sleg_condstructlist(
        b"orders",
        &SL_ORDERS,
        SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `_orderlist_sl_compat`: original field order for `_orderlist_desc`.
static ORDERLIST_SL_COMPAT: [SaveLoadCompat; 1] = [slc_var(b"first")];

/// `ORDLChunkHandler`: the order lists.
pub(crate) struct Ordl;
pub(crate) static ORDL: Ordl = Ordl;

impl RustChunkHandler for Ordl {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ORDL")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "iterates the live order list pool")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ORDERLIST_DESC)?;

        // SAFETY: The orders table's process-lifetime pool descriptor; saving changes no
        // list, and each step's reads end before the row is written.
        for (index, _, list) in unsafe { orders(services).pool().iter() } {
            // A pool index is below `OrderListID::End`.
            set_array_index(index as u32);
            sl_object(services, list.cast(), &ORDERLIST_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`OrderListID(index)` narrows the int index to its uint16_t"
    )]
    #[expect(unsafe_code, reason = "reads the live order list pool")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ORDERLIST_DESC, &ORDERLIST_SL_COMPAT)?;
        let orders = orders(services);

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let id = OrderListID::from_base(index as u16);
            // The errors of `new (OrderListID(index)) OrderList()`, returned before the
            // allocation so that no Rust frame spans the native throw.
            if id.index() >= OrderListID::End.index() {
                return Err(corrupt(format!(
                    "OrderList index {} out of range ({})",
                    id.base(),
                    OrderListID::End.base()
                )));
            }
            // SAFETY: The table's process-lifetime pool descriptor.
            if unsafe { orders.pool().is_valid_id(id) } {
                return Err(corrupt(format!(
                    "OrderList index {} already in use",
                    id.base()
                )));
            }
            let list = (orders.allocate_list_at)(id.base());
            sl_object(services, list.cast(), &slt)?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "iterates the live order list pool")]
    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let migrate_orders = version_before(SaveLoadVersion::SLV_ORDERS_OWNED_BY_ORDERLIST);

        // SAFETY: The orders table's process-lifetime pool descriptor; fixing pointers
        // allocates and frees no list.
        for (_, _, list) in unsafe { orders(services).pool().iter() } {
            sl_object(services, list.cast(), &ORDERLIST_DESC)?;

            if migrate_orders {
                let list = OrderListRef::of(list);
                collect_old_orders(list.old_order_index(), list.orders());
            }
        }
        Ok(())
    }
}

/// The exports of the C++ facades of the old order pool, which
/// `AfterLoadVehiclesPhase1` and the load's start and end call.
///
/// `GetOldOrder`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_order_get(ref_index: usize) -> *mut OldOrderSaveLoadItem {
    get_old_order(ref_index)
}

/// `ClearOldOrders`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_old_orders_clear() {
    clear_old_orders();
}

#[cfg(test)]
mod tests;
