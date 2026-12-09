/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file linkgraph_schedule_ffi.h Canonical graph/job record queues and native scheduler operations. */
#ifndef RUST_LINKGRAPH_SCHEDULE_FFI_H
#define RUST_LINKGRAPH_SCHEDULE_FFI_H
#include "linkgraph_ffi.h"
struct OpenTTDLiveGraph;
class LinkGraphJob;
struct OpenTTDScheduleQueues {
	OpenTTDLiveGraph *const *schedule; size_t schedule_len;
	OpenTTDLinkGraphJobRecord *const *running; size_t running_len;
};

/* Game-state mutex serializes queue entries; workers never access the queues.
 * The worker entry uses only its private job and immutable services.
 * Queue record pointers retain the native index + 1 encoding during load fixup.
 * Exported spans live only until the next owner mutation; copy in native code
 * before SlObject. Native staging publishes partial state on return and unwind, including recursive null cleanup. */
struct OpenTTDScheduleServices;
extern "C" {
void openttd_rust_schedule_run(const OpenTTDScheduleServices *, OpenTTDLinkGraphJobRecord *);
void openttd_rust_schedule_queue(const OpenTTDScheduleServices *, OpenTTDLiveGraph *);
void openttd_rust_schedule_spawn_all(const OpenTTDScheduleServices *);
void openttd_rust_schedule_clear();
void openttd_rust_schedule_shift(const OpenTTDScheduleServices *, int32_t);
void openttd_rust_schedule_after_load();
void openttd_rust_schedule_export(OpenTTDScheduleQueues *);
void openttd_rust_schedule_import(const OpenTTDScheduleQueues *);
}
#endif /* RUST_LINKGRAPH_SCHEDULE_FFI_H */
