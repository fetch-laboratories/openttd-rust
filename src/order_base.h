/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file order_base.h Base class for orders. */

#ifndef ORDER_BASE_H
#define ORDER_BASE_H

#include "order_type.h"
#include "rust/pool.hpp"
#include "core/bitmath_func.hpp"
#include "cargo_type.h"
#include "depot_type.h"
#include "station_type.h"
#include "vehicle_type.h"
#include "timer/timer_game_tick.h"
#include "saveload/saveload.h"
#include "rust/orders_ffi.h"

using OrderListPool = RustPool<OrderList, OrderListID, 128>;
extern OrderListPool _orderlist_pool;

template <typename, typename>
class EndianBufferWriter;

/* If you change this, keep in mind that it is saved on 3 places:
 * - Load_ORDR, all the global orders
 * - Vehicle -> current_order
 *
 * The members are the Rust record's (OpenTTDOrder); this adds no data.
 */
struct Order : OpenTTDOrder {
	Order() : OpenTTDOrder{0, 0, 0, CARGO_NO_REFIT, 0, 0, UINT16_MAX} {}
	Order(uint8_t type, uint8_t flags, DestinationID dest) : OpenTTDOrder{type, flags, dest.base(), CARGO_NO_REFIT, 0, 0, UINT16_MAX} {}

	/**
	 * Check whether this order is of the given type.
	 * @param type the type to check against.
	 * @return true if the order matches.
	 */
	inline bool IsType(OrderType type) const { return this->GetType() == type; }

	/**
	 * Get the type of order of this order.
	 * @return the order type.
	 */
	inline OrderType GetType() const { return (OrderType)GB(this->type, 0, 4); }

	void Free();

	void MakeGoToStation(StationID destination);
	void MakeGoToDepot(DestinationID destination, OrderDepotTypeFlags order, OrderNonStopFlags non_stop_type = OrderNonStopFlag::NoIntermediate, OrderDepotActionFlags action = {}, CargoType cargo = CARGO_NO_REFIT);
	void MakeGoToWaypoint(StationID destination);
	void MakeLoading(bool ordered);
	void MakeDummy();
	void MakeConditional(VehicleOrderID order);
	void MakeImplicit(StationID destination);

	/**
	 * Is this a 'goto' order with a real destination?
	 * @return True if the type is either #OT_GOTO_WAYPOINT, #OT_GOTO_DEPOT or #OT_GOTO_STATION.
	 */
	inline bool IsGotoOrder() const
	{
		return IsType(OT_GOTO_WAYPOINT) || IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION);
	}

	/**
	 * Gets the destination of this order.
	 * @pre IsType(OT_GOTO_WAYPOINT) || IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION).
	 * @return the destination of the order.
	 */
	inline DestinationID GetDestination() const { return DestinationID{this->dest}; }

	/**
	 * Sets the destination of this order.
	 * @param destination the new destination of the order.
	 * @pre IsType(OT_GOTO_WAYPOINT) || IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION).
	 */
	inline void SetDestination(DestinationID destination) { this->dest = destination.base(); }

	/**
	 * Is this order a refit order.
	 * @pre IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION)
	 * @return true if a refit should happen.
	 */
	inline bool IsRefit() const { return this->refit_cargo < NUM_CARGO || this->refit_cargo == CARGO_AUTO_REFIT; }

	/**
	 * Is this order a auto-refit order.
	 * @pre IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION)
	 * @return true if a auto-refit should happen.
	 */
	inline bool IsAutoRefit() const { return this->refit_cargo == CARGO_AUTO_REFIT; }

	/**
	 * Get the cargo to to refit to.
	 * @pre IsType(OT_GOTO_DEPOT) || IsType(OT_GOTO_STATION)
	 * @return the cargo type.
	 */
	inline CargoType GetRefitCargo() const { return this->refit_cargo; }

	void SetRefit(CargoType cargo);

	/**
	 * Is this order a OrderLoadType::FullLoad or OrderLoadType::FullLoadAny?
	 * @return true iff the order is a full load or full load any order.
	 */
	inline bool IsFullLoadOrder() const
	{
		OrderLoadType type = GetLoadType();
		return type == OrderLoadType::FullLoad || type == OrderLoadType::FullLoadAny;
	}

	/** How must the consist be loaded? */
	inline OrderLoadType GetLoadType() const { return static_cast<OrderLoadType>(GB(this->flags, 4, 3)); }
	/** How must the consist be unloaded? */
	inline OrderUnloadType GetUnloadType() const { return static_cast<OrderUnloadType>(GB(this->flags, 0, 3)); }
	/** At which stations must we stop? */
	inline OrderNonStopFlags GetNonStopType() const { return static_cast<OrderNonStopFlags>(GB(this->type, 6, 2)); }
	/** Where must we stop at the platform? */
	inline OrderStopLocation GetStopLocation() const { return static_cast<OrderStopLocation>(GB(this->type, 4, 2)); }
	/** What caused us going to the depot? */
	inline OrderDepotTypeFlags GetDepotOrderType() const { return static_cast<OrderDepotTypeFlags>(GB(this->flags, 0, 3)); }
	/** What are we going to do when in the depot. */
	inline OrderDepotActionFlags GetDepotActionType() const { return static_cast<OrderDepotActionFlags>(GB(this->flags, 3, 4)); }
	/** What variable do we have to compare? */
	inline OrderConditionVariable GetConditionVariable() const { return static_cast<OrderConditionVariable>(GB(this->dest, 11, 5)); }
	/** What is the comparator to use? */
	inline OrderConditionComparator GetConditionComparator() const { return static_cast<OrderConditionComparator>(GB(this->type, 5, 3)); }
	/** Get the order to skip to. */
	inline VehicleOrderID GetConditionSkipToOrder() const { return this->flags; }
	/** Get the value to base the skip on. */
	inline uint16_t GetConditionValue() const { return GB(this->dest, 0, 11); }

	/** Set how the consist must be loaded. */
	inline void SetLoadType(OrderLoadType load_type) { SB(this->flags, 4, 3, to_underlying(load_type)); }
	/** Set how the consist must be unloaded. */
	inline void SetUnloadType(OrderUnloadType unload_type) { SB(this->flags, 0, 3, to_underlying(unload_type)); }
	/** Set whether we must stop at stations or not. */
	inline void SetNonStopType(OrderNonStopFlags non_stop_type) { SB(this->type, 6, 2, non_stop_type.base()); }
	/** Set where we must stop at the platform. */
	inline void SetStopLocation(OrderStopLocation stop_location) { SB(this->type, 4, 2, to_underlying(stop_location)); }
	/** Set the cause to go to the depot. */
	inline void SetDepotOrderType(OrderDepotTypeFlags depot_order_type) { SB(this->flags, 0, 3, depot_order_type.base()); }
	/** Set what we are going to do in the depot. */
	inline void SetDepotActionType(OrderDepotActionFlags depot_service_type) { SB(this->flags, 3, 4, depot_service_type.base()); }
	/** Set variable we have to compare. */
	inline void SetConditionVariable(OrderConditionVariable condition_variable) { SB(this->dest, 11, 5, to_underlying(condition_variable)); }
	/** Set the comparator to use. */
	inline void SetConditionComparator(OrderConditionComparator condition_comparator) { SB(this->type, 5, 3, to_underlying(condition_comparator)); }
	/** Get the order to skip to. */
	inline void SetConditionSkipToOrder(VehicleOrderID order_id) { this->flags = order_id; }
	/** Set the value to base the skip on. */
	inline void SetConditionValue(uint16_t value) { SB(this->dest, 0, 11, value); }

	/* As conditional orders write their "skip to" order all over the flags, we cannot check the
	 * flags to find out if timetabling is enabled. However, as conditional orders are never
	 * autofilled we can be sure that any non-zero values for their wait_time and travel_time are
	 * explicitly set (but travel_time is actually unused for conditionals). */

	/** Does this order have an explicit wait time set? */
	inline bool IsWaitTimetabled() const { return this->IsType(OT_CONDITIONAL) ? this->wait_time > 0 : HasBit(this->flags, 3); }
	/** Does this order have an explicit travel time set? */
	inline bool IsTravelTimetabled() const { return this->IsType(OT_CONDITIONAL) ? this->travel_time > 0 : HasBit(this->flags, 7); }

	/** Get the time in ticks a vehicle should wait at the destination or 0 if it's not timetabled. */
	inline uint16_t GetTimetabledWait() const { return this->IsWaitTimetabled() ? this->wait_time : 0; }
	/** Get the time in ticks a vehicle should take to reach the destination or 0 if it's not timetabled. */
	inline uint16_t GetTimetabledTravel() const { return this->IsTravelTimetabled() ? this->travel_time : 0; }
	/** Get the time in ticks a vehicle will probably wait at the destination (timetabled or not). */
	inline uint16_t GetWaitTime() const { return this->wait_time; }
	/** Get the time in ticks a vehicle will probably take to reach the destination (timetabled or not). */
	inline uint16_t GetTravelTime() const { return this->travel_time; }

	/**
	 * Get the maxmimum speed in km-ish/h a vehicle is allowed to reach on the way to the
	 * destination.
	 * @return maximum speed.
	 */
	inline uint16_t GetMaxSpeed() const { return this->max_speed; }

	/** Set if the wait time is explicitly timetabled (unless the order is conditional). */
	inline void SetWaitTimetabled(bool timetabled) { if (!this->IsType(OT_CONDITIONAL)) AssignBit(this->flags, 3, timetabled); }
	/** Set if the travel time is explicitly timetabled (unless the order is conditional). */
	inline void SetTravelTimetabled(bool timetabled) { if (!this->IsType(OT_CONDITIONAL)) AssignBit(this->flags, 7, timetabled); }

	/**
	 * Set the time in ticks to wait at the destination.
	 * @param time Time to set as wait time.
	 */
	inline void SetWaitTime(uint16_t time) { this->wait_time = time;  }

	/**
	 * Set the time in ticks to take for travelling to the destination.
	 * @param time Time to set as travel time.
	 */
	inline void SetTravelTime(uint16_t time) { this->travel_time = time; }

	/**
	 * Set the maxmimum speed in km-ish/h a vehicle is allowed to reach on the way to the
	 * destination.
	 * @param speed Speed to be set.
	 */
	inline void SetMaxSpeed(uint16_t speed) { this->max_speed = speed; }

	TileIndex GetLocation(const Vehicle *v, bool airport = false) const;

	/** Checks if travel_time and wait_time apply to this order and if they are timetabled. */
	inline bool IsCompletelyTimetabled() const
	{
		if (!this->IsTravelTimetabled() && !this->IsType(OT_CONDITIONAL)) return false;
		if (!this->IsWaitTimetabled() && this->IsType(OT_GOTO_STATION) &&
				!this->GetNonStopType().Test(OrderNonStopFlag::NoDestination)) {
			return false;
		}
		return true;
	}

	void AssignOrder(const Order &other);
	bool Equals(const Order &other) const;

	void ConvertFromOldSavegame();
};

static_assert(sizeof(Order) == sizeof(OpenTTDOrder) && alignof(Order) == alignof(OpenTTDOrder));
static_assert(std::is_trivially_copyable_v<Order> && std::is_trivially_destructible_v<Order>);

#include "abi-record-old_order.h"

/** Thin scoped view of an order backup's Rust order allocation. Structural
 * writes invalidate pointers at the same logical operations as std::vector. */
class RustOrderVector {
	std::unique_ptr<OpenTTDOrderVector, decltype(&openttd_rust_order_vector_delete)> owner{openttd_rust_order_vector_new(), openttd_rust_order_vector_delete};
public:
	RustOrderVector() = default;
	RustOrderVector(const RustOrderVector &) = delete;
	RustOrderVector &operator=(const RustOrderVector &) = delete;
	RustOrderVector(RustOrderVector &&src) : RustOrderVector() { this->owner.swap(src.owner); }
	RustOrderVector &operator=(RustOrderVector &&src) {
		if (this == &src) { this->clear(); return *this; }
		RustOrderVector empty;
		this->owner = std::move(src.owner);
		src.owner = std::move(empty.owner);
		return *this;
	}
	size_t size() const { return this->owner->length; }
	bool empty() const { return this->size() == 0; }
	Order *data() const { return static_cast<Order *>(this->owner->data); }
	Order *begin() { return this->data(); }
	Order *end() { return this->empty() ? this->data() : this->data() + this->size(); }
	const Order *begin() const { return this->data(); }
	const Order *end() const { return this->empty() ? this->data() : this->data() + this->size(); }
	Order &operator[](size_t index) { return this->data()[index]; }
	const Order &operator[](size_t index) const { return this->data()[index]; }
	void clear() { openttd_rust_order_vector_resize(this->owner.get(), 0); }
	void resize(size_t size) { openttd_rust_order_vector_resize(this->owner.get(), size); }
	template <typename Iterator> void assign(Iterator first, Iterator last) { openttd_rust_order_vector_assign(this->owner.get(), std::to_address(first), std::distance(first, last)); }
	void assign(const Order *first, const Order *last) { openttd_rust_order_vector_assign(this->owner.get(), first, first == last ? 0 : last - first); }
	RustOrderVector &operator=(std::vector<Order> &&src) { this->assign(src.data(), src.data() + src.size()); src.clear(); return *this; }
	Order &emplace_back() { size_t index = this->size(); this->resize(index + 1); return (*this)[index]; }
	void emplace_back(Order &&order) { openttd_rust_order_vector_insert(this->owner.get(), this->size(), &order); }
	Order *emplace(Order *pos, Order &&order) { size_t index = this->empty() ? 0 : pos - this->data(); openttd_rust_order_vector_insert(this->owner.get(), index, &order); return this->data() + index; }
	void erase(Order *pos) { openttd_rust_order_vector_erase(this->owner.get(), pos - this->data()); }
	OpenTTDOrderVector *GetRustOwner() const { return this->owner.get(); }
};

OldOrderSaveLoadItem *GetOldOrder(size_t pool_index);
OldOrderSaveLoadItem &AllocateOldOrder(size_t pool_index);

void InsertOrder(Vehicle *v, Order &&new_o, VehicleOrderID sel_ord);

/**
 * Shared order list linking together the linked list of orders and the list
 *  of vehicles sharing this order list.
 */
struct OrderList : OrderListPool::PoolItem<&_orderlist_pool> {
	RustPoolRecord<OrderListPool, OrderList, OpenTTDOrderListRecord, &openttd_rust_order_list_delete> record; ///< The members and orders, Rust's record.

	/** Default constructor producing an invalid order list. */
	OrderList() : record(_orderlist_pool, this->index.base(), this, openttd_rust_order_list_new()) {}

	/**
	 * Create an order list with the given order chain for the given vehicle.
	 *  @param chain pointer to the first order of the order chain
	 *  @param v any vehicle using this orderlist
	 */
	OrderList(Order &&order, Vehicle *v) : OrderList()
	{
		openttd_rust_order_vector_insert(&this->record->orders, this->record->orders.length, &order);
		this->Initialize(v);
	}

	OrderList(std::vector<Order> &&orders, Vehicle *v) : OrderList()
	{
		openttd_rust_order_vector_assign(&this->record->orders, orders.data(), orders.size());
		orders.clear();
		this->Initialize(v);
	}

	OrderList(Vehicle *v) : OrderList()
	{
		this->Initialize(v);
	}

	/** Destructor. Invalidates OrderList for re-usage by the pool. */
	~OrderList() {}

	/** The list's members and orders, read and written in place. */
	OpenTTDOrderListRecord &Record() const { return *this->record; }
	void Initialize(Vehicle *v);

	void RecalculateTimetableDuration();

	/**
	 * Get the first order of the order chain.
	 * @return the first order of the chain.
	 */
	inline VehicleOrderID GetFirstOrder() const { return this->record->orders.length == 0 ? INVALID_VEH_ORDER_ID : 0; }

	inline std::span<const Order> GetOrders() const { return {static_cast<const Order *>(this->record->orders.data), this->record->orders.length}; }
	inline std::span<Order> GetOrders() { return {static_cast<Order *>(this->record->orders.data), this->record->orders.length}; }

	/**
	 * Get a certain order of the order chain.
	 * @param index zero-based index of the order within the chain.
	 * @return the order at position index.
	 */
	const Order *GetOrderAt(VehicleOrderID index) const
	{
		if (index >= this->GetNumOrders()) return nullptr;
		return &this->GetOrders()[index];
	}

	Order *GetOrderAt(VehicleOrderID index)
	{
		if (index >= this->GetNumOrders()) return nullptr;
		return &this->GetOrders()[index];
	}

	/**
	 * Get the last order of the order chain.
	 * @return the last order of the chain.
	 */
	inline VehicleOrderID GetLastOrder() const { return this->record->orders.length == 0 ? INVALID_VEH_ORDER_ID : (this->GetNumOrders() - 1); }

	/**
	 * Get the order after the given one or the first one, if the given one is the
	 * last one.
	 * @param curr Order to find the next one for.
	 * @return Next order.
	 */
	inline VehicleOrderID GetNext(VehicleOrderID cur) const
	{
		if (this->record->orders.length == 0) return INVALID_VEH_ORDER_ID;
		return static_cast<VehicleOrderID>((cur + 1) % this->GetNumOrders());
	}

	/**
	 * Get number of orders in the order list.
	 * @return number of orders in the chain.
	 */
	inline VehicleOrderID GetNumOrders() const { return static_cast<VehicleOrderID>(this->record->orders.length); }

	/**
	 * Get number of manually added orders in the order list.
	 * @return number of manual orders in the chain.
	 */
	inline VehicleOrderID GetNumManualOrders() const { return this->record->num_manual_orders; }

	void GetNextStoppingStation(std::vector<StationID> &next_station, const Vehicle *v, VehicleOrderID first = INVALID_VEH_ORDER_ID, uint hops = 0) const;

	void InsertOrderAt(Order &&order, VehicleOrderID index);

	/**
	 * Is this a shared order list?
	 * @return whether this order list is shared among multiple vehicles
	 */
	inline bool IsShared() const { return this->record->num_vehicles > 1; };

	/**
	 * Get the first vehicle of this vehicle chain.
	 * @return the first vehicle of the chain.
	 */
	inline Vehicle *GetFirstSharedVehicle() const { return this->record->first_shared; }

	/**
	 * Return the number of vehicles that share this orders list
	 * @return the count of vehicles that use this shared orders list
	 */
	inline uint GetNumVehicles() const { return this->record->num_vehicles; }

	/**
	 * Adds the given vehicle to this shared order list.
	 * @note This is supposed to be called after the vehicle has been inserted
	 *       into the shared vehicle chain.
	 * @param v vehicle to add to the list
	 */
	inline void AddVehicle([[maybe_unused]] Vehicle *v) { ++this->record->num_vehicles; }

	bool IsCompleteTimetable() const;

	/**
	 * Gets the total duration of the vehicles timetable or Ticks::INVALID_TICKS is the timetable is not complete.
	 * @return total timetable duration or Ticks::INVALID_TICKS for incomplete timetables
	 */
	inline TimerGameTick::Ticks GetTimetableTotalDuration() const { return this->IsCompleteTimetable() ? this->record->timetable_duration : Ticks::INVALID_TICKS; }

	/**
	 * Gets the known duration of the vehicles timetable even if the timetable is not complete.
	 * @return known timetable duration
	 */
	inline TimerGameTick::Ticks GetTimetableDurationIncomplete() const { return this->record->timetable_duration; }

	/**
	 * Gets the known duration of the vehicles orders, timetabled or not.
	 * @return  known order duration.
	 */
	inline TimerGameTick::Ticks GetTotalDuration() const { return this->record->total_duration; }

	/**
	 * Must be called if an order's timetable is changed to update internal book keeping.
	 * @param delta By how many ticks has the timetable duration changed
	 */
	void UpdateTimetableDuration(TimerGameTick::Ticks delta) { this->record->timetable_duration += delta; }

	/**
	 * Must be called if an order's timetable is changed to update internal book keeping.
	 * @param delta By how many ticks has the total duration changed
	 */
	void UpdateTotalDuration(TimerGameTick::Ticks delta) { this->record->total_duration += delta; }

	void FreeChain(bool keep_orderlist = false);
};

inline OrderListLink::operator OrderList *() const noexcept { return this->record == nullptr ? nullptr : this->record->shell; }
inline OrderListLink &OrderListLink::operator=(OrderList *list) noexcept { this->record = list == nullptr ? nullptr : list->record.get(); return *this; }
inline OrderList *OrderListLink::operator->() const noexcept { return this->record->shell; }

#endif /* ORDER_BASE_H */
