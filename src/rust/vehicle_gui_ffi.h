/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_gui_ffi.h The pictures of vehicles and the vehicle windows, for the C++ windows. */
#ifndef RUST_VEHICLE_GUI_FFI_H
#define RUST_VEHICLE_GUI_FFI_H
#include "call_ffi.h"
#include "../vehicle_type.h"
#include <cstdint>
struct OpenTTDVehicle;
struct OpenTTDWindow;
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_shared_orders(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_refit_window(const OpenTTDVehicle *v, uint8_t order, OpenTTDWindow *parent, bool auto_refit);
}
#endif /* RUST_VEHICLE_GUI_FFI_H */
