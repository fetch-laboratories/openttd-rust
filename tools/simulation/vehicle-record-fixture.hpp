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
#define FIXTURE_AIRPORT_SPEC(st) GetStationAirportSpec(st)
#define FIXTURE_HANGAR_TILE(st, num) GetStationHangarTile(st, num)
#define FIXTURE_NUM_HANGARS(st) openttd_rust_station_airport_get_num_hangars(&(st)->Record())
#define FIXTURE_CONVERT_STATE(st, cargo) openttd_rust_goods_convert_state(FIXTURE_FIELD(st, goods)[cargo].status.base())
/* A station's name, packets, catchment and nearby industries, which the candidate has as views. */
#define FIXTURE_NAME(st) RustBytesView(FIXTURE_FIELD(st, name))
#define FIXTURE_CARGO(st, ct) GetCargo(FIXTURE_FIELD(st, goods)[ct])
#define FIXTURE_NEW_CARGO(st, ct) (openttd_rust_goods_entry_create_data(&FIXTURE_FIELD(st, goods)[ct]), FIXTURE_CARGO(st, ct))
#define FIXTURE_TOTAL_COUNT(st, ct) TotalCount(FIXTURE_FIELD(st, goods)[ct])
#define FIXTURE_CATCHMENT_TILES(st) GetStationCatchmentTiles(st)
#define FIXTURE_CATCHMENT_RADIUS(st) openttd_rust_station_catchment_radius((st)->record)
#define FIXTURE_INDUSTRIES_NEAR(st) GetStationIndustriesNear(st)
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
#define FIXTURE_AIRPORT_SPEC(st) ((st)->airport.GetSpec())
#define FIXTURE_HANGAR_TILE(st, num) ((st)->airport.GetHangarTile(num))
#define FIXTURE_NUM_HANGARS(st) ((st)->airport.GetNumHangars())
#define FIXTURE_CONVERT_STATE(st, cargo) ((st)->goods[cargo].ConvertState())
#define FIXTURE_NAME(st) ((st)->name)
#define FIXTURE_CARGO(st, ct) ((st)->goods[ct].GetData().cargo)
#define FIXTURE_NEW_CARGO(st, ct) ((st)->goods[ct].GetOrCreateData().cargo)
#define FIXTURE_TOTAL_COUNT(st, ct) ((st)->goods[ct].TotalCount())
#define FIXTURE_CATCHMENT_TILES(st) ((st)->catchment_tiles)
#define FIXTURE_CATCHMENT_RADIUS(st) ((st)->GetCatchmentRadius())
#define FIXTURE_INDUSTRIES_NEAR(st) ((st)->industries_near)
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

/** `member = values`, of a station's vector member. */
#ifdef WITH_RUST
extern "C" void openttd_test_vector_assign(void *, const void *, size_t, size_t, size_t);
template <typename T>
inline void FixtureVectorAssign(RustVector<T> &member, const std::vector<T> &values) { openttd_test_vector_assign(&member, values.data(), values.size(), sizeof(T), alignof(T)); }
#else
template <typename T>
inline void FixtureVectorAssign(std::vector<T> &member, const std::vector<T> &values) { member = values; }
#endif
/** A copy of a station's vector member. */
template <typename V>
inline std::vector<typename V::value_type> FixtureVectorCopy(const V &member) { return {member.begin(), member.end()}; }
/** `member.resize(size)`. */
template <typename V>
inline void FixtureVectorResize(V &member, size_t size)
{
	auto copy = FixtureVectorCopy(member);
	copy.resize(size);
	FixtureVectorAssign(member, copy);
}
/** `member.push_back(value)`. */
template <typename V>
inline void FixtureVectorPush(V &member, const typename V::value_type &value)
{
	auto copy = FixtureVectorCopy(member);
	copy.push_back(value);
	FixtureVectorAssign(member, copy);
}
/** A station's vector member, restored at the end of the scope. */
template <typename V>
struct FixtureVectorBackup {
	V &member;
	std::vector<typename V::value_type> saved;
	explicit FixtureVectorBackup(V &member) : member(member), saved(FixtureVectorCopy(member)) {}
	FixtureVectorBackup(const FixtureVectorBackup &) = delete;
	FixtureVectorBackup &operator=(const FixtureVectorBackup &) = delete;
	~FixtureVectorBackup() { FixtureVectorAssign(this->member, this->saved); }
};

/** `st->GetRoadStopRandomBits(tile)`. */
template <typename S>
inline uint8_t FixtureRoadStopRandomBits(const S *st, TileIndex tile)
{
	for (const auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) if (data.tile == tile) return data.random_bits;
	return 0;
}
/** `st->GetRoadStopAnimationFrame(tile)`. */
template <typename S>
inline uint8_t FixtureRoadStopAnimationFrame(const S *st, TileIndex tile)
{
	for (const auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) if (data.tile == tile) return data.animation_frame;
	return 0;
}
/** `st->SetRoadStopAnimationFrame(tile, frame)`, for a tile with or without data. */
template <typename S>
inline void FixtureSetRoadStopAnimationFrame(S *st, TileIndex tile, uint8_t frame)
{
	for (auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) if (data.tile == tile) { data.animation_frame = frame; return; }
	FixtureVectorPush(FIXTURE_FIELD(st, custom_roadstop_tile_data), {tile, 0, frame});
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
