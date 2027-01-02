/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file type_registry_ffi.h The rail and road type registry (`type_registry.rs`): its
 * exports. NewGRF loading resets and rebuilds the types outside the game
 * loop and command execution. C++ reads the types in place through references to Rust's
 * statics. No Rust borrow crosses a callback. */
#ifndef RUST_TYPE_REGISTRY_FFI_H
#define RUST_TYPE_REGISTRY_FFI_H
struct OpenTTDRailTypeInfo;
struct OpenTTDRoadTypeInfo;
extern "C" {
OpenTTDRailTypeInfo *openttd_rust_railtypes();
OpenTTDRoadTypeInfo *openttd_rust_roadtypes();
}
#endif
