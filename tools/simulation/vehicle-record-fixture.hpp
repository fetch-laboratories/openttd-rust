/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle-record-fixture.hpp Vehicle and station field access for fixtures compiled against both games: the candidate's shared record, the reference's members. */
#pragma once
#include "tile_type.h"
#include "vehicle_base.h"
#include "vehicle_func.h"
#include <string_view>
#include <type_traits>
#include <vector>

#ifdef WITH_RUST
#include "rust/owned_bytes.h"
#define FIXTURE_FIELD(v, field) ((v)->Record().field)
#define FIXTURE_CONSIST(v, field) ((v)->Record().consist->field)
#define FIXTURE_GET(v, Name, field) ((v)->Get##Name())
#define FIXTURE_SET(v, Name, field, value) ((v)->Set##Name(value))
#define FIXTURE_DELETE(v) openttd_rust_vehicle_delete((v)->record, &GetRustVehicleServices())
#define FIXTURE_SET_NEXT(v, next) FixtureSetNext(v, next)
#define FIXTURE_UPDATE_POSITION(v) openttd_rust_occupancy_update(&GetRustSharedServices(), (v)->record, false)
inline void FixtureSetNext(Vehicle *v, Vehicle *next) { openttd_rust_vehicle_set_next(v->record, next == nullptr ? nullptr : next->record); }
/* A station's airport and goods, whose C++ methods the candidate has as functions. */
#define FIXTURE_AIRPORT_AREA(st) GetStationAirportArea(st)
#define FIXTURE_HANGAR_TILE(st, num) GetStationHangarTile(st, num)
#define FIXTURE_NUM_HANGARS(st) openttd_rust_station_airport_get_num_hangars(&(st)->Record())
/* A station's name and packets, which the candidate has as views. */
#define FIXTURE_NAME(st) RustBytesView(FIXTURE_FIELD(st, name))
#define FIXTURE_CARGO(st, ct) GetCargo(FIXTURE_FIELD(st, goods)[ct])
#define FIXTURE_NEW_CARGO(st, ct) (openttd_rust_goods_entry_create_data(&FIXTURE_FIELD(st, goods)[ct]), FIXTURE_CARGO(st, ct))
#define FIXTURE_TOTAL_COUNT(st, ct) TotalCount(FIXTURE_FIELD(st, goods)[ct])
/** A typed value as the candidate record stores it. */
template <typename T>
constexpr auto FixtureRaw(T value)
{
	if constexpr (std::is_enum_v<T>) {
		return static_cast<std::underlying_type_t<T>>(value);
	} else {
		return value.base();
	}
}
#else
#define FIXTURE_FIELD(v, field) ((v)->field)
#define FIXTURE_CONSIST(v, field) ((v)->field)
#define FIXTURE_GET(v, Name, field) ((v)->field)
#define FIXTURE_SET(v, Name, field, value) ((v)->field = (value))
#define FIXTURE_DELETE(v) delete (v)
#define FIXTURE_SET_NEXT(v, next) (v)->SetNext(next)
#define FIXTURE_UPDATE_POSITION(v) (v)->UpdatePosition()
#define FIXTURE_AIRPORT_AREA(st) ((st)->airport)
#define FIXTURE_HANGAR_TILE(st, num) ((st)->airport.GetHangarTile(num))
#define FIXTURE_NUM_HANGARS(st) ((st)->airport.GetNumHangars())
#define FIXTURE_NAME(st) ((st)->name)
#define FIXTURE_CARGO(st, ct) ((st)->goods[ct].GetData().cargo)
#define FIXTURE_NEW_CARGO(st, ct) ((st)->goods[ct].GetOrCreateData().cargo)
#define FIXTURE_TOTAL_COUNT(st, ct) ((st)->goods[ct].TotalCount())
template <typename T>
constexpr T FixtureRaw(T value)
{
	return value;
}
#endif
#define FIXTURE_FIELD_TYPE(v, field) std::remove_reference_t<decltype(FIXTURE_FIELD(v, field))>

/** `st->name = text`. */
template <typename S>
inline void FixtureSetName(S *st, std::string_view text)
{
#ifdef WITH_RUST
	RustBytesAssign(FIXTURE_FIELD(st, name), text);
#else
	st->name = text;
#endif
}
#ifdef WITH_RUST
inline void FixtureOrderMakeGoToStation(Order &order, StationID destination)
{
	openttd_rust_order_station(&order, destination.base());
}
inline void FixtureOrderMakeGoToDepot(Order &order, DestinationID destination, OrderDepotTypeFlags order_type, OrderNonStopFlags non_stop_type = OrderNonStopFlag::NoIntermediate, OrderDepotActionFlags action = {}, CargoType cargo = CARGO_NO_REFIT)
{
	openttd_rust_order_depot(&order, destination.base(), order_type.base(), non_stop_type.base(), action.base(), cargo);
}
inline void FixtureOrderMakeConditional(Order &order, VehicleOrderID jump_to)
{
	openttd_rust_order_conditional(&order, jump_to);
}
#else
inline void FixtureOrderMakeGoToStation(Order &order, StationID destination)
{
	order.MakeGoToStation(destination);
}
inline void FixtureOrderMakeGoToDepot(Order &order, DestinationID destination, OrderDepotTypeFlags order_type, OrderNonStopFlags non_stop_type = OrderNonStopFlag::NoIntermediate, OrderDepotActionFlags action = {}, CargoType cargo = CARGO_NO_REFIT)
{
	order.MakeGoToDepot(destination, order_type, non_stop_type, action, cargo);
}
inline void FixtureOrderMakeConditional(Order &order, VehicleOrderID jump_to)
{
	order.MakeConditional(jump_to);
}
#endif
