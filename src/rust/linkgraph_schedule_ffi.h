/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_schedule_ffi.h Canonical graph/job record queues and native scheduler operations. */
#ifndef RUST_LINKGRAPH_SCHEDULE_FFI_H
#define RUST_LINKGRAPH_SCHEDULE_FFI_H
#include "linkgraph_ffi.h"
struct OpenTTDLiveGraph;
class LinkGraphJob;

/* Game-state mutex serializes queue entries; workers never access the queues.
 * The worker entry uses only its private job and immutable services. */
struct OpenTTDScheduleServices;
struct OpenTTDCompanyServices;
struct OpenTTDStationServices;
extern "C" {
void openttd_rust_schedule_run(const OpenTTDScheduleServices *, OpenTTDLinkGraphJobRecord *);
void openttd_rust_schedule_queue(const OpenTTDScheduleServices *, OpenTTDLiveGraph *);
void openttd_rust_schedule_clear();
void openttd_rust_schedule_shift(const OpenTTDScheduleServices *, int32_t);
/* AfterLoadLinkGraphs, with the company table's network state and the station table. */
void openttd_rust_linkgraph_after_load(const OpenTTDScheduleServices *, const OpenTTDCompanyServices *, const OpenTTDStationServices *);
}
#endif /* RUST_LINKGRAPH_SCHEDULE_FFI_H */
