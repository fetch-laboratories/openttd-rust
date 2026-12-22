/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file objectives_table.h The native operations the goal, story and league commands use. */
#ifndef RUST_OBJECTIVES_TABLE_H
#define RUST_OBJECTIVES_TABLE_H
#include "service_defaults.hpp"
#include "byte_span_ffi.h"
struct OpenTTDCompanyServices;
struct OpenTTDRoadCommandServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleSchedulerServices;
struct OpenTTDObjectivesServices {
	const OpenTTDCompanyServices *company;
	const OpenTTDRoadCommandServices *road_commands;
	const OpenTTDVehicleSchedulerServices *scheduler;
	const OpenTTDSharedServices *shared;
	bool (*industry_valid)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(industry_valid);
	void (*question_show)(uint16_t, uint8_t, uint32_t, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(question_show);
	void (*story_show)(uint8_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(story_show);
};
#endif /* RUST_OBJECTIVES_TABLE_H */
