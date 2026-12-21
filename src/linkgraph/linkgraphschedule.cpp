/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file linkgraphschedule.cpp Definition of link graph schedule used for cargo distribution. */

#include "../stdafx.h"
#include "linkgraphschedule.h"
#include "linkgraphjob.h"
#include "../command_func.h"
#include "../network/network.h"
#include "../misc_cmd.h"
#include "../rust/cargo_registry_ffi.h"
#include "../rust/linkgraph_schedule_table.h"
#include "../rust/services_ffi.h"
#include "../rust/services_linkgraph.h"
#include "../rust/saveload_ffi.h"
#include "../saveload/saveload.h"
#include "../settings_internal.h"
#include "../settings_table.h"

#include "../safeguards.h"

/**
 * Static instance of LinkGraphSchedule.
 * Note: This instance is created on task start.
 *       Lazy creation on first usage results in a data race between the CDist threads.
 */
/* static */ LinkGraphSchedule LinkGraphSchedule::instance;

static_assert(LinkGraphSchedule::SPAWN_JOIN_TICK == 21 && EconomyTime::SECONDS_PER_DAY == 2);
const OpenTTDScheduleServices LinkGraphSchedule::services = {
	.cargo = &GetRustCargoRegistryServices(),
	.destroy_job = +[](OpenTTDLinkGraphJobRecord *j) noexcept { delete j->shell; },
	.graphs = &GetRustLiveGraphServices(),
	.job_pool = &_link_graph_job_pool.descriptor,
	.linkgraph_settings = +[](OpenTTDSaveLoadTable *table) noexcept {
		/* GetLinkGraphJobDesc's settings rows, built on the first call and kept. */
		static std::vector<SaveLoad> saveloads;
		if (saveloads.empty()) GetSaveLoadFromSettingTable(_linkgraph_settings, saveloads);
		*table = {saveloads.data(), saveloads.size()};
	},
	.new_job = +[](const OpenTTDLiveGraph *g) noexcept { return &(new LinkGraphJob(*g->shell))->Record(); },
	.new_job_at = +[](uint16_t index) noexcept { return &(new (LinkGraphJobID(index)) LinkGraphJob())->Record(); },
	.shared = &_rust_shared_services,
	.start_thread = +[](OpenTTDLinkGraphJobRecord *j) noexcept { return j->shell->StartThread(); },
};
void LinkGraphSchedule::Queue(LinkGraph *g) { openttd_rust_schedule_queue(&services, g->RustState()); }
void LinkGraphSchedule::Clear() { openttd_rust_schedule_clear(); }
void LinkGraphSchedule::ShiftDates(TimerGameEconomy::Date interval) { openttd_rust_schedule_shift(&services, interval.base()); }


LinkGraphSchedule::LinkGraphSchedule() = default;
LinkGraphSchedule::~LinkGraphSchedule() { this->Clear(); }
