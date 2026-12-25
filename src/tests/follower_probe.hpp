/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file follower_probe.hpp Native-test bridge to production Rust follower methods. */
#ifndef FOLLOWER_PROBE_HPP
#define FOLLOWER_PROBE_HPP
#include "../pathfinder/follow_track.hpp"
#include "../rust/services_ffi.h"
#include <memory>
extern "C" {
/** Opaque boxed Rust follower. */
struct OpenTTDTestFollower;
/** Follower fields read after each call. */
struct OpenTTDTestFollowerOutput {
	bool followed;
	uint32_t old_tile, new_tile;
	int32_t tiles_skipped;
	uint16_t new_td_bits;
	uint8_t old_td, exitdir;
	bool is_tunnel, is_bridge, is_station;
	uint8_t err;
};
OpenTTDTestFollower *openttd_test_follower_new(uint8_t, OpenTTDVehicle *, uint8_t, uint64_t, bool, bool);
void openttd_test_follower_delete(OpenTTDTestFollower *);
OpenTTDTestFollowerOutput openttd_test_follower_follow(const OpenTTDSharedServices *, OpenTTDTestFollower *, uint32_t, uint8_t);
OpenTTDTestFollowerOutput openttd_test_follower_mask(const OpenTTDSharedServices *, OpenTTDTestFollower *);
}
/** The production `CFollowTrackFreeRail` of an owner and its rail types. */
struct FollowerProbeFreeRail {
	enum ErrorCode : uint8_t { EC_NONE, EC_OWNER, EC_RAIL_ROAD_TYPE, EC_90DEG, EC_NO_WAY, EC_RESERVED };
	std::unique_ptr<OpenTTDTestFollower, decltype(&openttd_test_follower_delete)> state;
	TrackdirBits new_td_bits = TRACKDIR_BIT_NONE;
	ErrorCode err = EC_NONE;
	FollowerProbeFreeRail(Owner owner, RailTypes types) :
		state(openttd_test_follower_new(TRANSPORT_RAIL, nullptr, owner.base(), types.base(), true, false), openttd_test_follower_delete) {}
	bool Follow(TileIndex tile, Trackdir td) { return this->Read(openttd_test_follower_follow(&GetRustSharedServices(), this->state.get(), tile.base(), td)); }
	bool MaskReservedTracks() { return this->Read(openttd_test_follower_mask(&GetRustSharedServices(), this->state.get())); }
private:
	bool Read(const OpenTTDTestFollowerOutput &out)
	{
		this->new_td_bits = static_cast<TrackdirBits>(out.new_td_bits);
		this->err = static_cast<ErrorCode>(out.err);
		return out.followed;
	}
};
#endif /* FOLLOWER_PROBE_HPP */
