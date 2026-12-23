/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_consist.h Properties for front vehicles/consists. */

#ifndef BASE_CONSIST_H
#define BASE_CONSIST_H

#include "core/enum_type.hpp"

/** Bit numbers in #Vehicle::vehicle_flags. */
enum class VehicleFlag : uint8_t {
	LoadingFinished = 0, ///< Vehicle has finished loading.
	CargoUnloading = 1, ///< Vehicle is unloading cargo.
	BuiltAsPrototype = 2, ///< Vehicle is a prototype (accepted as exclusive preview).
	TimetableStarted = 3, ///< Whether the vehicle has started running on the timetable yet.
	AutofillTimetable = 4, ///< Whether the vehicle should fill in the timetable automatically.
	AutofillPreserveWaitTime = 5, ///< Whether non-destructive auto-fill should preserve waiting times
	StopLoading = 6, ///< Don't load anymore during the next load cycle.
	PathfinderLost = 7, ///< Vehicle's pathfinder is lost.
	ServiceIntervalIsCustom = 8, ///< Service interval is custom.
	ServiceIntervalIsPercent = 9, ///< Service interval is percent.
};
using VehicleFlags = EnumBitSet<VehicleFlag, uint16_t>;

#endif /* BASE_CONSIST_H */
