/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file change-info-fixture.hpp One Action 0 property handler call over a fixture's bytes, through the loader's own handler in each game. */
#ifndef CHANGE_INFO_FIXTURE_HPP
#define CHANGE_INFO_FIXTURE_HPP
#include "newgrf/newgrf_internal.h"
#include <span>

/** What one handler call left: its ChangeInfoResult (-1 where a read failed), whether a read failed, and the bytes left. */
struct ChangeInfoFixtureResult {
	int result;
	bool bounds;
	size_t remaining;
};

/**
 * `GrfChangeInfoHandler<Feature>::Reserve` or `Activation` over `data`, with `_cur_gps.grffile` as the caller set it.
 * The candidate's handlers are Rust's, reached through the loader's export; the reference calls its native member with a native reader.
 */
template <GrfSpecFeature Feature>
static ChangeInfoFixtureResult ChangeInfoFixture(GrfLoadingStage stage, uint first, uint last, int prop, std::span<const uint8_t> data)
{
#ifdef WITH_RUST
	ChangeInfoResult result{};
	size_t left = data.size();
	auto entry = stage == GLS_RESERVE ? openttd_rust_grf_change_info_reserve : openttd_rust_grf_change_info_activation;
	const bool read = entry(&GetRustGrfLoadingServices(), Feature, first, last, prop, data.data(), data.size(), &result, &left) != 0;
	return {read ? static_cast<int>(result) : -1, !read, left};
#else
	ByteReader reader(data.data(), data.size());
	try {
		const ChangeInfoResult result = stage == GLS_RESERVE ? GrfChangeInfoHandler<Feature>::Reserve(first, last, prop, reader) : GrfChangeInfoHandler<Feature>::Activation(first, last, prop, reader);
		return {static_cast<int>(result), false, reader.Remaining()};
	} catch (const OTTDByteReaderSignal &) {
		return {-1, true, reader.Remaining()};
	}
#endif
}
#endif
