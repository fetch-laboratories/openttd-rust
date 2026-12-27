/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session_ffi.h Simulation-session control and named native exception frames. */
#ifndef RUST_SESSION_FFI_H
#define RUST_SESSION_FFI_H
#include "world_generation_ffi.h"
#include "vehicle_ffi.h"
#include "vehicle_scheduler_table.h"
#include "linkgraph_schedule_ffi.h"
#include "../fios.h"
#include "../saveload/saveload.h"
#include "station_service_ffi.h"
#include "vehicle_visits_ffi.h"
#include "news_ffi.h"
#include "../strings_type.h"
struct NewGRFScanCallback;
struct OpenTTDSessionFrame;
struct ScriptUnwind;
struct OpenTTDNetworkActionsStorage;
struct OpenTTDNetworkFrameServices;
struct OpenTTDDisasterServices;
struct OpenTTDEngineLoadingServices;
struct OpenTTDSubsidyServices;
/* Native objects are placement-constructed here; Rust never interprets the bytes. */
struct alignas(16) OpenTTDSessionFrameStorage { std::byte storage[4096]; };
struct alignas(16) OpenTTDWorldFrameStorage { std::byte storage[8192]; };
/* Serialized entries; native resource/exception frames live on their callers' stacks.
 * No state access spans a callback, progress yield, reset or network reentry. */
#include "abi-table-session.h"
const OpenTTDSessionServices &GetRustSessionServices() noexcept;
EncodedString RustEncodedString(std::string_view bytes);
EncodedString RustEncodedString(OpenTTDByteSpan bytes);
std::string_view RustEncodedBytes(const EncodedString &string) noexcept;
void RustAskUnsafeUnpause(OpenTTDByteSpan caption, OpenTTDByteSpan message) noexcept;
OpenTTDWorldFrame *RustWorldFrameBegin(OpenTTDWorldFrameStorage *) noexcept;
bool RustWorldFrameEnd(OpenTTDSessionFrame *, OpenTTDWorldFrame *, uint8_t) noexcept;
OpenTTDVehicleSchedulerTables RustVehicleSchedulerTables(OpenTTDCommandCost *refit = nullptr, OpenTTDCommandCost *temporary = nullptr, OpenTTDRoadCommandSlot *road_slot = nullptr) noexcept;
extern "C" {
void openttd_rust_session_settings();
uint8_t openttd_rust_session_switch_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, SwitchMode);
extern "C++" inline bool openttd_rust_session_switch(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1, SwitchMode a2) { return openttd_rust_session_switch_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_session_state_loop_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *);
uint8_t openttd_rust_session_game_loop_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *);
extern "C++" inline bool openttd_rust_session_game_loop(const OpenTTDSessionServices *a0, OpenTTDSessionFrame *a1) { return openttd_rust_session_game_loop_abi(a0, a1) != 0; }
void openttd_rust_change_autosave_frequency(bool reset);
[[noreturn]]
void openttd_rust_fatal_error(OpenTTDByteSpan message);
void openttd_rust_handle_exit_game_request();
int32_t openttd_rust_main(const OpenTTDSessionServices *, OpenTTDSessionFrame *, const OpenTTDByteSpan *arguments, size_t count);
void openttd_rust_open_browser(OpenTTDByteSpan url);
[[noreturn]]
void openttd_rust_user_error(OpenTTDByteSpan message);
uint8_t openttd_rust_session_scan_abi(NewGRFScanCallback *);
extern "C++" inline bool openttd_rust_session_scan(NewGRFScanCallback *a0) { return openttd_rust_session_scan_abi(a0) != 0; }
}
#endif
