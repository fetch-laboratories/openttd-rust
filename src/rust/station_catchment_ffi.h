/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_catchment_ffi.h Rust-owned station catchment, rectangles and nearby sets. */
#ifndef RUST_STATION_CATCHMENT_FFI_H
#define RUST_STATION_CATCHMENT_FFI_H
#include "service_defaults.hpp"
#include "linkgraph_ffi.h"
#include <cstdint>
#include <cstddef>
struct OpenTTDBaseStation;
struct Industry;
struct OpenTTDSharedServices;
struct OpenTTDIndustryTileServices;
struct OpenTTDObjectServices;
struct OpenTTDTownLeaves;
struct OpenTTDStationServices;
struct OpenTTDVehicleVisits;

struct OpenTTDStationCatchmentServices;
const OpenTTDStationCatchmentServices &GetRustStationCatchmentServices() noexcept;

extern "C" {
struct OpenTTDBitmapTileArea *openttd_rust_station_catchment_tiles(OpenTTDBaseStation *);
}

/**
 * Borrowed facade over a Rust-owned StationList, preserving the native ordered
 * set's reader interface. It never outlives the owner and is not copied.
 */
template <class TStation>
class RustStationList {
	const OpenTTDStationList *list;
	const RustVector<OpenTTDStationListEntry> &View() const { return this->list->entries; }
public:
	class const_iterator {
		const OpenTTDStationListEntry *entry;
	public:
		using iterator_category = std::forward_iterator_tag;
		using value_type = TStation *;
		using difference_type = std::ptrdiff_t;
		using pointer = TStation *const *;
		using reference = TStation *;
		explicit const_iterator(const OpenTTDStationListEntry *entry = nullptr) : entry(entry) {}
		TStation *operator*() const { return TStation::From(this->entry->station); }
		const_iterator &operator++() { ++this->entry; return *this; }
		const_iterator operator++(int) { const_iterator old = *this; ++this->entry; return old; }
		bool operator==(const const_iterator &other) const = default;
		uint16_t Id() const { return this->entry->id; }
	};
	explicit RustStationList(const OpenTTDStationList *list) : list(list) {}
	RustStationList(const RustStationList &) = delete;
	RustStationList &operator=(const RustStationList &) = delete;
	const_iterator begin() const { return const_iterator(this->View().begin()); }
	const_iterator end() const { return const_iterator(this->View().end()); }
	size_t size() const { return this->View().size(); }
	bool empty() const { return this->size() == 0; }
	/** Ordered-set lookup by the StationCompare key. */
	const_iterator find(const TStation *st) const
	{
		const auto &view = this->View();
		const OpenTTDStationListEntry *last = view.end();
		const OpenTTDStationListEntry *at = std::lower_bound(view.begin(), last, st->index.base(), [](const OpenTTDStationListEntry &e, uint16_t id) { return e.id < id; });
		return (at != last && at->id == st->index.base()) ? const_iterator(at) : const_iterator(last);
	}
};
#endif /* RUST_STATION_CATCHMENT_FFI_H */
