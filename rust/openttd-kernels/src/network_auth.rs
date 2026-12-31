/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The authentication of a game connection (`network_server.cpp`, `network_client.cpp`): the
//! records of the sockets own the handlers and, once the connection is encrypted, the streams.
//! A handler is resolved once per entry, and no borrow of it crosses the window that asks for a
//! password. The contract of `network_socket.rs` covers every pointer to a socket.
#![allow(unsafe_code, missing_docs)]
use crate::auth;
use crate::debug::debug;
use crate::network_client::{self as client, ServerStatus};
use crate::network_core;
use crate::network_crypto::{
    NetworkAuthenticationMethod, NetworkAuthenticationMethodMask, RequestResult, ResponseResult,
    ensure_valid_secret_key_and_update_public_key,
};
use crate::network_frame::{Services, packet_new, packet_send};
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket::{self as socket, GameSocket};
use crate::network_type::{NetworkErrorCode, NetworkRecvStatus};
use crate::packet::State;
use crate::random_func::random_bytes_with_fallback;
use crate::settings_type::settings_client;
use crate::tcp_game::PacketGameType;
use crate::window::installed::show_network_need_password;

/// `ServerNetworkGameSocketHandler::SendAuthRequest`: request the game password.
#[expect(
    unsafe_code,
    reason = "hands the settings to the handler, and writes the packet"
)]
pub(crate) fn send_auth_request(f: &Services, socket: *mut GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendAuthRequest()",
        socket::client_id(socket).to_underlying()
    );

    /* Invalid packet when status is anything but STATUS_INACTIVE or STATUS_AUTH_GAME. */
    if !matches!(
        server::status(socket),
        ClientStatus::STATUS_INACTIVE | ClientStatus::STATUS_AUTH_GAME
    ) {
        return socket::specialized_close(
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
        );
    }

    debug!(
        net,
        9,
        "client[{}] status = AUTH_GAME",
        socket::client_id(socket).to_underlying()
    );
    server::set_status(socket, ClientStatus::STATUS_AUTH_GAME);

    /* Reset 'lag' counters */
    crate::network_connection::reset_lag(socket);

    if server::authentication_handler(socket).is_null() {
        let network = &settings_client().network;
        // SAFETY: The settings live for the process.
        let handler = unsafe {
            auth::server_new(
                random_bytes_with_fallback,
                network.server_password.as_ptr(),
                network.server_authorized_keys.as_ptr(),
                NetworkAuthenticationMethodMask::from_element(
                    NetworkAuthenticationMethod::X25519_KeyExchangeOnly,
                )
                .set(NetworkAuthenticationMethod::X25519_PAKE)
                .set(NetworkAuthenticationMethod::X25519_AuthorizedKey),
            )
        };
        server::set_authentication_handler(socket, Some(handler));
    }

    let owner = server::authentication_handler(socket);
    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_AUTH_REQUEST);
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    unsafe {
        auth::send_request(owner, &raw mut p);
    }

    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendAuthResponse`: only the password method uses `password`,
/// the game password as requested.
#[expect(unsafe_code, reason = "writes the packet with the live handler")]
pub(crate) fn send_auth_response(password: &[u8]) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendAuthResponse()");

    let my_client = client::my_client();
    let owner = client::authentication_handler(my_client);
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_AUTH_RESPONSE);
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    unsafe {
        auth::send_response(owner, &raw mut p, password);
    }
    packet_send(my_client, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkAuthenticationPasswordRequest::Reply`: the password that the player gave.
pub fn reply_password(password: &[u8]) {
    send_auth_response(password);
}

/// `ClientGamePasswordRequestHandler::AskUserForPassword`.
fn ask_user_for_password() {
    let server_password = client::join_server_password();
    if server_password.is_empty() {
        show_network_need_password();
    } else {
        send_auth_response(&server_password);
    }
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_AUTH_REQUEST`.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled with the live handler"
)]
pub(crate) fn receive_server_auth_request(
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    if !matches!(
        client::status(game),
        ServerStatus::STATUS_JOIN | ServerStatus::STATUS_AUTH_GAME
    ) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    debug!(net, 9, "Client::status = AUTH_GAME");
    client::set_status(game, ServerStatus::STATUS_AUTH_GAME);

    debug!(net, 9, "Client::Receive_SERVER_AUTH_REQUEST()");

    if client::authentication_handler(game).is_null() {
        let secret = ensure_valid_secret_key_and_update_public_key();
        let handler = auth::client_new(random_bytes_with_fallback, &secret);
        client::set_authentication_handler(game, Some(handler));
    }
    let owner = client::authentication_handler(game);
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    match unsafe { auth::receive_request(owner, p) } {
        RequestResult::ReadyForResponse => send_auth_response(b""),

        RequestResult::AwaitUserInput => {
            // The original's handler asks where it reads the request, just before it answers this.
            ask_user_for_password();
            NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
        }

        _ => NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
    }
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_ENABLE_ENCRYPTION`.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled with the live handler"
)]
pub(crate) fn receive_server_enable_encryption(
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    if client::status(game) != ServerStatus::STATUS_AUTH_GAME {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    let owner = client::authentication_handler(game);
    if owner.is_null() {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    debug!(net, 9, "Client::Receive_SERVER_ENABLE_ENCRYPTION()");

    // SAFETY: The module's contract: the socket's live handler, and the packet.
    if !unsafe { auth::receive_enable(owner, p) } {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let receive = auth::create_server_to_client_encryption_handler(owner);
    let send = auth::create_client_to_server_encryption_handler(owner);
    network_core::enable_encryption(socket::base(game), receive, send);
    client::set_authentication_handler(game, None);

    debug!(net, 9, "Client::status = ENCRYPTED");
    client::set_status(game, ServerStatus::STATUS_ENCRYPTED);

    client::send_identify()
}

/// `GetErrorForAuthenticationMethod` (`network_server.cpp`).
fn get_error_for_authentication_method(method: NetworkAuthenticationMethod) -> NetworkErrorCode {
    match method {
        NetworkAuthenticationMethod::X25519_PAKE => NetworkErrorCode::NETWORK_ERROR_WRONG_PASSWORD,
        NetworkAuthenticationMethod::X25519_AuthorizedKey => {
            NetworkErrorCode::NETWORK_ERROR_NOT_ON_ALLOW_LIST
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// `ServerNetworkGameSocketHandler::SendEnableEncryption`: notify the client that the
/// authentication has completed and tell that for the remainder of this socket encryption is
/// enabled.
#[expect(unsafe_code, reason = "writes the packet with the live handler")]
fn send_enable_encryption(
    f: &Services,
    socket: *mut GameSocket,
    owner: *mut auth::Handler,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendEnableEncryption()",
        socket::client_id(socket).to_underlying()
    );

    /* Invalid packet when status is anything but STATUS_AUTH_GAME. */
    if server::status(socket) != ClientStatus::STATUS_AUTH_GAME {
        return socket::specialized_close(
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
        );
    }

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_ENABLE_ENCRYPTION);
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    unsafe {
        auth::send_enable(owner, &raw mut p);
    }
    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_AUTH_RESPONSE`.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled with the live handler"
)]
pub(crate) fn receive_client_auth_response(
    f: &Services,
    socket: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    if server::status(socket) != ClientStatus::STATUS_AUTH_GAME {
        return crate::network_connection::send_error(
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            crate::network_connection::EMPTY_TEXT,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_AUTH_RESPONSE()",
        socket::client_id(socket).to_underlying()
    );

    let owner = server::authentication_handler(socket);
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    let authentication_method = unsafe { (*owner).method() };
    // SAFETY: The module's contract: the socket's live handler, and the packet.
    match unsafe { auth::receive_response(owner, p) } {
        ResponseResult::Authenticated => (),

        ResponseResult::RetryNextMethod => return send_auth_request(f, socket),

        _ => {
            return crate::network_connection::send_error(
                f,
                socket,
                get_error_for_authentication_method(authentication_method),
                crate::network_connection::EMPTY_TEXT,
            );
        }
    }

    let status = send_enable_encryption(f, socket, owner);
    if status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
        return status;
    }

    // SAFETY: The module's contract: the socket's handler is live; the key is a copy.
    let peer_public_key = unsafe { (*owner).peer_public_key() };
    let receive = auth::create_client_to_server_encryption_handler(owner);
    let send = auth::create_server_to_client_encryption_handler(owner);
    network_core::enable_encryption(socket::base(socket), receive, send);
    server::set_peer_public_key(socket, peer_public_key);
    server::set_authentication_handler(socket, None);

    debug!(
        net,
        9,
        "client[{}] status = IDENTIFY",
        socket::client_id(socket).to_underlying()
    );
    server::set_status(socket, ClientStatus::STATUS_IDENTIFY);

    /* Reset 'lag' counters */
    crate::network_connection::reset_lag(socket);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}
