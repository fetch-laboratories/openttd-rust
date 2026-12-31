/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_crypto.cpp Native interfaces for Rust network authentication. */
#include "../stdafx.h"
#include "network_crypto_internal.h"
#include "core/packet.h"
#include "../string_func.h"
#include "../safeguards.h"

OpenTTDAuthStream *NetworkAuthenticationHandler::CreateClientToServerEncryptionHandler() const { return openttd_rust_auth_create_client_to_server_encryption_handler(this->GetRustHandler()); }
OpenTTDAuthStream *NetworkAuthenticationHandler::CreateServerToClientEncryptionHandler() const { return openttd_rust_auth_create_server_to_client_encryption_handler(this->GetRustHandler()); }

RustAuthenticationServerHandler::RustAuthenticationServerHandler(const RustVector<uint8_t> *password, const NetworkAuthorizedKeys *authorized_keys, NetworkAuthenticationMethodMask mask) :
	handler(openttd_rust_auth_server_new(password, authorized_keys, mask.base())) {}

void RustAuthenticationServerHandler::SendRequest(Packet &p) { openttd_rust_auth_handler_send_request(this->handler.get(), p.Record()); }
NetworkAuthenticationServerHandler::ResponseResult RustAuthenticationServerHandler::ReceiveResponse(Packet &p) { return static_cast<ResponseResult>(openttd_rust_auth_handler_receive_response(this->handler.get(), p.Record())); }
void RustAuthenticationServerHandler::SendEnableEncryption(Packet &p) { openttd_rust_auth_handler_send_enable(this->handler.get(), p.Record()); }
bool RustAuthenticationServerHandler::CanBeUsed() const { return openttd_rust_auth_handler_can_be_used(this->handler.get()) != 0; }

std::string_view RustAuthenticationServerHandler::GetName() const { size_t size; auto name = openttd_rust_auth_handler_name(this->handler.get(), &size); return {reinterpret_cast<const char *>(name), size}; }

std::unique_ptr<NetworkAuthenticationServerHandler> NetworkAuthenticationServerHandler::Create(const RustVector<uint8_t> *password, const NetworkAuthorizedKeys *authorized_keys, NetworkAuthenticationMethodMask mask)
{
	return std::make_unique<RustAuthenticationServerHandler>(password, authorized_keys, mask);
}
