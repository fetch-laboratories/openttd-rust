/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file network_crypto.h Crypto specific bits of the network handling.
 *
 * This provides a set of functionality to perform authentication combined with a key exchange,
 * to create a shared secret as well as encryption using those shared secrets.
 *
 * For the authentication/key exchange, the server determines the available methods and creates
 * the appropriate \c NetworkAuthenticationServerHandler. This will be used to create a request
 * for the client, which instantiates a \c NetworkAuthenticationClientHandler to handle that
 * request.
 * At the moment there are three types of request: key exchange only, password-authenticated key
 * exchange (PAKE) and authorized keys. When the request is for a password, the user is asked
 * for the password via an essentially asynchronous callback from the client handler. For the
 * other requests no input from the user is needed, and these are immediately ready to generate
 * the response for the server.
 *
 * The server will validate the response resulting in either the user being authenticated or not.
 * When the user failed authentication, there might be a possibility to retry. For example when
 * the server has configured authorized keys and passwords; when the client fails with the
 * authorized keys, it will retry with the password.
 *
 * Once the key exchange/authentication has been done, the server can signal the client to
 * upgrade the network connection to use encryption using the shared secret of the key exchange.
 */

#ifndef NETWORK_CRYPTO_H
#define NETWORK_CRYPTO_H

#include "network_type.h"
#include "../rust/auth_ffi.h"
#include "../rust/network_client_ffi.h"
#include "../rust/string_services.h"
#include "../rust/owned_bytes.h"

/**
 * A request for a password in the context of network authentication, of the client's connection to its server.
 */
class NetworkAuthenticationPasswordRequest {
public:
	/**
	 * Reply to the request with the given password.
	 */
	void Reply(std::string_view password) { openttd_rust_network_client_reply_password(RustByteSpan(password)); }
};

/** The authentication method that can be used. */
enum class NetworkAuthenticationMethod : uint8_t {
	X25519_KeyExchangeOnly, ///< No actual authentication is taking place, just perform a x25519 key exchange. This method is not supported for the admin connection.
	X25519_PAKE, ///< Authentication using x25519 password-authenticated key agreement.
	X25519_AuthorizedKey, ///< Authentication using x22519 key exchange and authorized keys.
	End, ///< Must ALWAYS be on the end of this list!! (period)
};

/** The mask of authentication methods that can be used. */
using NetworkAuthenticationMethodMask = EnumBitSet<NetworkAuthenticationMethod, uint16_t>;

/**
 * Base class for cryptographic authentication handlers.
 */
class NetworkAuthenticationHandler {
protected:
	virtual OpenTTDAuthHandler *GetRustHandler() const noexcept = 0;

public:
	virtual ~NetworkAuthenticationHandler() = default;

	/**
	 * Get the name of the handler for debug messages.
	 * @return The name of the handler.
	 */
	virtual std::string_view GetName() const = 0;

	/**
	 * Create a stream to encrypt or decrypt messages from the client to the server.
	 * @return The stream for the client to server encryption, for NetworkSocketHandler::EnableEncryption.
	 */
	OpenTTDAuthStream *CreateClientToServerEncryptionHandler() const;

	/**
	 * Create a stream to encrypt or decrypt messages from the server to the client.
	 * @return The stream for the server to client encryption, for NetworkSocketHandler::EnableEncryption.
	 */
	OpenTTDAuthStream *CreateServerToClientEncryptionHandler() const;
};

/**
 * Base class for server side cryptographic authentication handlers.
 */
class NetworkAuthenticationServerHandler : public NetworkAuthenticationHandler {
public:
	/** The processing result of receiving a response. */
	enum class ResponseResult : uint8_t {
		Authenticated, ///< The client was authenticated successfully.
		NotAuthenticated, ///< All authentications for this handler have been exhausted.
		RetryNextMethod, ///< The client failed to authenticate, but there is another method to try.
	};

	/**
	 * Create the request to send to the client.
	 * @param p The packet to write the request to.
	 */
	virtual void SendRequest(struct Packet &p) = 0;

	/**
	 * Read the response from the client.
	 * @param p The packet to read the response from.
	 * @return The \c ResponseResult describing the result.
	 */
	virtual ResponseResult ReceiveResponse(struct Packet &p) = 0;

	/**
	 * Create the request to enable encryption to the client.
	 * @param p The packet to write the enable encryption request to.
	 */
	virtual void SendEnableEncryption(struct Packet &p) = 0;

	/**
	 * Checks whether this handler can be used with the current configuration.
	 * For example when there is no password, the handler cannot be used.
	 * @return True when this handler can be used.
	 */
	virtual bool CanBeUsed() const = 0;

	/**
	 * Create the handler for the methods that are configured and that the client supports.
	 * @param password The setting with the password; an empty one means no password check will be performed.
	 * @param authorized_keys The setting with the authorized keys.
	 * @param client_supported_method_mask Bitmask of the methods that are supported by the client.
	 * @return The new handler, which reads both settings anew at each use.
	 */
	static std::unique_ptr<NetworkAuthenticationServerHandler> Create(const RustVector<uint8_t> *password, const NetworkAuthorizedKeys *authorized_keys, NetworkAuthenticationMethodMask client_supported_method_mask = {NetworkAuthenticationMethod::X25519_KeyExchangeOnly, NetworkAuthenticationMethod::X25519_PAKE, NetworkAuthenticationMethod::X25519_AuthorizedKey});
};

#endif /* NETWORK_CRYPTO_H */
