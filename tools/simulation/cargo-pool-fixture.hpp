/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The cargo packets a fixture makes in both roles. The original's are C++ pool
 * items with constructors; the candidate's are Rust records (cargo_storage.rs)
 * of Rust's pool. Both roles get one name for each operation the consoles use:
 * FixtureNewPacket is `new` and FixtureCanAllocatePackets CanAllocateItem. The
 * candidate's production functions serve wherever C++ has one. The header
 * retires with its last user (#736).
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
inline bool FixtureCanAllocatePackets(size_t count = 1) { return CanAllocateCargoPacket(count); }
inline CargoPacket *FixtureNewPacket(uint16_t count, uint16_t periods, StationID first, TileIndex source_xy, Money feeder_share) { return NewCargoPacket(count, periods, first, source_xy, feeder_share); }
#else
using RoadStopStatusFlag = RoadStop::RoadStopStatusFlag;
inline bool FixtureCanAllocatePackets(size_t count = 1) { return CargoPacket::CanAllocateItem(count); }
inline CargoPacket *FixtureNewPacket(uint16_t count, uint16_t periods, StationID first, TileIndex source_xy, Money feeder_share) { return new CargoPacket(count, periods, first, source_xy, feeder_share); }
#endif
#endif /* CARGO_POOL_FIXTURE_HPP */
