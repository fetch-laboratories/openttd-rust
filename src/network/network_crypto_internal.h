/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_crypto_internal.h Native facades for Rust authentication owners. */
#ifndef NETWORK_CRYPTO_INTERNAL_H
#define NETWORK_CRYPTO_INTERNAL_H
#include "network_crypto.h"
#include "../rust/auth_owner.hpp"

constexpr size_t X25519_KEY_SIZE = 32;

class RustAuthenticationServerHandler : public NetworkAuthenticationServerHandler {
protected:
	RustAuthHandler handler;
public:
	RustAuthenticationServerHandler(const RustVector<uint8_t> *password, const NetworkAuthorizedKeys *authorized_keys, NetworkAuthenticationMethodMask mask);
	OpenTTDAuthHandler *GetRustHandler() const noexcept override { return this->handler.get(); }
	void SendRequest(Packet &p) override;
	ResponseResult ReceiveResponse(Packet &p) override;
	std::string_view GetName() const override;
	bool CanBeUsed() const override;
	void SendEnableEncryption(Packet &p) override;
};

#endif /* NETWORK_CRYPTO_INTERNAL_H */
