/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file auth_ffi.h Opaque Rust authentication handlers and encryption streams. */
#ifndef OPENTTD_RUST_AUTH_FFI_H
#define OPENTTD_RUST_AUTH_FFI_H
#include "call_ffi.h"
#include "rust_vector.h"
#include <stddef.h>
#include <stdint.h>

struct NetworkAuthorizedKeys;
struct OpenTTDPacketState;
struct OpenTTDAuthHandler;
struct OpenTTDAuthStream;

/* Calls are serialized. A handler reads its password and its authorized keys at each use from the
 * settings it was given, which outlive it. Owners and streams allocate/free in Rust. Native
 * success values are uint8_t. */
extern "C" {
OpenTTDAuthHandler *OPENTTD_RUST_CALL openttd_rust_auth_server_new(const RustVector<uint8_t> *password, const NetworkAuthorizedKeys *authorized_keys, uint16_t mask);
void OPENTTD_RUST_CALL openttd_rust_auth_handler_destroy(OpenTTDAuthHandler *);
const uint8_t *OPENTTD_RUST_CALL openttd_rust_auth_handler_name(const OpenTTDAuthHandler *, size_t *);
uint8_t OPENTTD_RUST_CALL openttd_rust_auth_handler_can_be_used(const OpenTTDAuthHandler *);
void OPENTTD_RUST_CALL openttd_rust_auth_handler_send_request(OpenTTDAuthHandler *, OpenTTDPacketState *);
uint8_t OPENTTD_RUST_CALL openttd_rust_auth_handler_receive_response(OpenTTDAuthHandler *, OpenTTDPacketState *);
void OPENTTD_RUST_CALL openttd_rust_auth_handler_send_enable(OpenTTDAuthHandler *, OpenTTDPacketState *);
OpenTTDAuthStream *OPENTTD_RUST_CALL openttd_rust_auth_create_client_to_server_encryption_handler(const OpenTTDAuthHandler *);
OpenTTDAuthStream *OPENTTD_RUST_CALL openttd_rust_auth_create_server_to_client_encryption_handler(const OpenTTDAuthHandler *);
void OPENTTD_RUST_CALL openttd_rust_auth_stream_destroy(OpenTTDAuthStream *);
}
#endif /* OPENTTD_RUST_AUTH_FFI_H */
