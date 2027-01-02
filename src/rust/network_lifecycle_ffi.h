/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_lifecycle_ffi.h Session connection and server lifecycle, which Rust owns (network_lifecycle.rs). */
#ifndef RUST_NETWORK_LIFECYCLE_FFI_H
#define RUST_NETWORK_LIFECYCLE_FFI_H
extern "C" {
void openttd_rust_network_sockets_shutdown();
}
#endif /* RUST_NETWORK_LIFECYCLE_FFI_H */
