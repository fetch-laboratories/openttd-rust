/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_schedule_ffi.h Canonical graph/job record queues and native scheduler operations. */
#ifndef RUST_LINKGRAPH_SCHEDULE_FFI_H
#define RUST_LINKGRAPH_SCHEDULE_FFI_H
#include "linkgraph_ffi.h"
struct OpenTTDLiveGraph;

/* Game-state mutex serializes queue entries; workers never access the queues. */
struct OpenTTDScheduleServices;
struct OpenTTDCompanyServices;
struct OpenTTDStationServices;
extern "C" {
void openttd_rust_linkgraph_job_pool_clean();
void openttd_rust_schedule_clear();
void openttd_rust_schedule_shift(const OpenTTDScheduleServices *, int32_t);
}
#endif /* RUST_LINKGRAPH_SCHEDULE_FFI_H */
