/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file pbs.cpp PBS support routines */

#include "stdafx.h"
#include "pbs.h"

#include "rust/pbs_ffi.h"
#include "rust/services_rail.h"

#include "safeguards.h"

const OpenTTDPbsServices &GetPbsServices() noexcept
{
	static const OpenTTDPbsServices s{
		.shared = &GetRustSharedServices(),
		.train = &GetTrainServices(),
		.show_reservation = RustShowTrackReservation,
#if !defined(NDEBUG) || defined(WITH_ASSERT)
		.assertions = true,
#else
		.assertions = false,
#endif
		.rail90 = RustRail90Disallowed,
	};
	return s;
}
TrackBits GetReservedTrackbits(TileIndex t) { return static_cast<TrackBits>(openttd_rust_pbs_reserved(&GetPbsServices(), t.base())); }
