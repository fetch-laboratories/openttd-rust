/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The cargo packets a fixture makes, reads and deletes, in both roles. The
 * original's are C++ pool items with constructors, destructors and member functions; the
 * candidate's are Rust records (cargo_storage.rs) of Rust's pool. Both roles
 * get one name for each operation the consoles use: FixtureNewPacket is `new`,
 * FixtureDeletePacket `delete`, FixtureCanAllocatePackets CanAllocateItem, and FixturePacketSource
 * CargoPacket::GetSource. The candidate's production functions serve wherever C++ has one.
 * The header retires with its last user (#736).
 */
#ifndef CARGO_POOL_FIXTURE_HPP
#define CARGO_POOL_FIXTURE_HPP
#include "economy_base.h"
#include "roadstop_base.h"
#include "station_base.h"
#include "vehicle_base.h"
#ifdef WITH_RUST
#include "rust/pool.hpp"
#include "rust/services_ffi.h"
#include "rust/vehicle_services.h"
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
#else
using RoadStopStatusFlag = RoadStop::RoadStopStatusFlag;
inline bool FixtureCanAllocatePackets(size_t count = 1) { return CargoPacket::CanAllocateItem(count); }
inline CargoPacket *FixtureNewPacket(uint16_t count, uint16_t periods, StationID first, TileIndex source_xy, Money feeder_share) { return new CargoPacket(count, periods, first, source_xy, feeder_share); }
inline CargoPacket *FixtureNewPacket(StationID first, uint16_t count, Source source) { return new CargoPacket(first, count, source); }
inline void FixtureDeletePacket(CargoPacket *cp) { delete cp; }
inline Source FixturePacketSource(const CargoPacket *cp) { return cp->GetSource(); }
#endif
#endif /* CARGO_POOL_FIXTURE_HPP */
