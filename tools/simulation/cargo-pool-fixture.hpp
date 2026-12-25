/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The cargo packets and road stops a fixture makes, reads and deletes, in both roles. The
 * original's are C++ pool items with constructors, destructors and member functions; the
 * candidate's are Rust records (cargo_storage.rs, roadstop_base.rs) of Rust's pools. Both roles
 * get one name for each operation the consoles use: FixtureNewPacket is `new`,
 * FixtureDeletePacket `delete`, FixtureCanAllocatePackets CanAllocateItem, FixturePacketSource
 * CargoPacket::GetSource, FixtureRoadStops RoadStop::Iterate, FixtureStopEntry
 * RoadStop::GetEntry, FixtureLeaveStop RoadStop::Leave, and FixtureTruncateCargo empties a station's cargo list. The candidate's
 * production functions serve wherever C++ has one. The header retires with its last user (#736).
 */
#ifndef CARGO_POOL_FIXTURE_HPP
#define CARGO_POOL_FIXTURE_HPP
#include "economy_base.h"
#include "roadstop_base.h"
#include "station_base.h"
#include "vehicle_base.h"
/** One entry point of a drive-through road stop. */
struct FixtureEntry {
	int length;   ///< RoadStop::Entry::GetLength
	int occupied; ///< RoadStop::Entry::GetOccupied
};
#ifdef WITH_RUST
#include "rust/pool.hpp"
#include "rust/services_ffi.h"
#include "rust/vehicle_services.h"
#include "rust/road_stop_ffi.h"
#include "roadveh.h"
extern "C" {
void openttd_test_cargo_packet_delete(CargoPacket *);
}
inline bool FixtureCanAllocatePackets(size_t count = 1) { return CanAllocateCargoPacket(count); }
inline CargoPacket *FixtureNewPacket(uint16_t count, uint16_t periods, StationID first, TileIndex source_xy, Money feeder_share) { return NewCargoPacket(count, periods, first, source_xy, feeder_share); }
/** The constructor of a packet of new cargo, whose other members are the defaults. */
inline CargoPacket *FixtureNewPacket(StationID first, uint16_t count, Source source)
{
	CargoPacket *cp = NewCargoPacket(count, 0, first, INVALID_TILE, 0);
	cp->source_id = source.id;
	cp->source_type = to_underlying(source.type);
	return cp;
}
inline void FixtureDeletePacket(CargoPacket *cp) { openttd_test_cargo_packet_delete(cp); }
inline Source FixturePacketSource(const CargoPacket *cp) { return {cp->source_id, static_cast<SourceType>(cp->source_type)}; }
inline auto FixtureRoadStops()
{
	static const RustPoolView<RoadStop, RoadStopID> pool{openttd_rust_road_stop_pool()};
	return pool.Iterate();
}
inline FixtureEntry FixtureStopEntry(const RoadStop *rs, DiagDirection dir)
{
	const OpenTTDRoadStopEntry &entry = dir >= DIAGDIR_SW ? rs->entries->west : rs->entries->east;
	return {entry.length, entry.occupied};
}
inline void FixtureLeaveStop(RoadStop *, RoadVehicle *v) { openttd_rust_road_stop_leave(&GetRustSharedServices(), RustVehicle(v), v->GetRustState()); }
inline void FixtureTruncateCargo(const StationCargoList &cargo) { openttd_rust_station_cargo_list_truncate(cargo.RustOwner(), CargoStorageServices(), UINT_MAX); }
#else
using RoadStopStatusFlag = RoadStop::RoadStopStatusFlag;
inline bool FixtureCanAllocatePackets(size_t count = 1) { return CargoPacket::CanAllocateItem(count); }
inline CargoPacket *FixtureNewPacket(uint16_t count, uint16_t periods, StationID first, TileIndex source_xy, Money feeder_share) { return new CargoPacket(count, periods, first, source_xy, feeder_share); }
inline CargoPacket *FixtureNewPacket(StationID first, uint16_t count, Source source) { return new CargoPacket(first, count, source); }
inline void FixtureDeletePacket(CargoPacket *cp) { delete cp; }
inline Source FixturePacketSource(const CargoPacket *cp) { return cp->GetSource(); }
inline auto FixtureRoadStops() { return RoadStop::Iterate(); }
inline FixtureEntry FixtureStopEntry(const RoadStop *rs, DiagDirection dir) { return {rs->GetEntry(dir).GetLength(), rs->GetEntry(dir).GetOccupied()}; }
inline void FixtureLeaveStop(RoadStop *rs, RoadVehicle *v) { rs->Leave(v); }
template <class T> void FixtureTruncateCargo(T &cargo) { cargo.Truncate(); }
#endif
#endif /* CARGO_POOL_FIXTURE_HPP */
