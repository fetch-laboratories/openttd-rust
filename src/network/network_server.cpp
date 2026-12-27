/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_server.cpp Server part of the network protocol. */

#include "../stdafx.h"
#include "../strings_func.h"
#include "core/network_game_info.h"
#include "network_admin.h"
#include "network_server.h"
#include "network_udp.h"
#include "network_base.h"
#include "../console_func.h"
#include "../company_base.h"
#include "../command_func.h"
#include "../saveload/saveload.h"
#include "../station_base.h"
#include "../genworld.h"
#include "../company_func.h"
#include "../company_gui.h"
#include "../company_cmd.h"
#include "../roadveh.h"
#include "../order_backup.h"
#include "../core/pool_func.hpp"
#include "../core/random_func.hpp"
#include "../company_cmd.h"
#include "../rev.h"
#include "../timer/timer.h"
#include "../timer/timer_game_calendar.h"
#include "../timer/timer_game_economy.h"
#include "../timer/timer_game_realtime.h"
#include <mutex>
#include <condition_variable>

#include "table/strings.h"

#include "../rust/company_services.h"
#include "../rust/presentation_services.h"
#include "../rust/network_auth_ffi.h"
#include "../rust/network_connection_ffi.h"
#include "abi-table-network_connection.h"
#include "../rust/session_native.hpp"
#include "../rust/owned_bytes.h"

#include "../safeguards.h"

/* This file handles all the server-commands */

/** Make very sure the preconditions given in network_type.h are actually followed */
static_assert(NetworkClientSocketPool::MAX_SIZE > MAX_CLIENTS);

/** The pool with clients. */
NetworkClientSocketPool _networkclientsocket_pool("NetworkClientSocket");
INSTANTIATE_POOL_METHODS(NetworkClientSocket)

/** Instantiate the listen sockets. */
template SocketList TCPListenHandler<ServerNetworkGameSocketHandler, PACKET_SERVER_FULL, PACKET_SERVER_BANNED>::sockets;

static NetworkAuthenticationDefaultPasswordProvider _password_provider(_settings_client.network.server_password); ///< Provides the password validation for the game's password.
static NetworkAuthenticationDefaultAuthorizedKeyHandler _authorized_key_handler(_settings_client.network.server_authorized_keys); ///< Provides the authorized key handling for the game authentication.

/** Writing a savegame directly to a number of packets. */
struct PacketWriter {
	ServerNetworkGameSocketHandler *cs; ///< Socket we are associated with.
	std::unique_ptr<Packet> current; ///< The packet we're currently writing to.
	size_t total_size;                  ///< Total size of the compressed savegame.
	std::deque<std::unique_ptr<Packet>> packets; ///< Packet queue of the savegame; send these "slowly" to the client. Cannot be a std::queue as we want to push the map size packet in front of the data packets.
	std::mutex mutex;                   ///< Mutex for making threaded saving safe.
	std::condition_variable exit_sig;   ///< Signal for threaded destruction of this packet writer.

	/**
	 * Create the packet writer.
	 * @param cs The socket handler we're making the packets for.
	 */
	PacketWriter(ServerNetworkGameSocketHandler *cs) : cs(cs), total_size(0)
	{
	}

	/** Make sure everything is cleaned up. */
	~PacketWriter()
	{
		std::unique_lock<std::mutex> lock(this->mutex);

		while (this->cs != nullptr) this->exit_sig.wait(lock);

		/* This must all wait until the Destroy function is called. */

		this->packets.clear();
		this->current = nullptr;
	}

	/**
	 * Begin the destruction of this packet writer. It can happen in two ways:
	 * in the first case the client disconnected while saving the map. In this
	 * case the saving has not finished and killed this PacketWriter. In that
	 * case we simply set cs to nullptr, triggering the appending to fail due to
	 * the connection problem and eventually triggering the destructor. In the
	 * second case the destructor is already called, and it is waiting for our
	 * signal which we will send. Only then the packets will be removed by the
	 * destructor.
	 */
	void Destroy()
	{
		std::unique_lock<std::mutex> lock(this->mutex);

		this->cs = nullptr;

		this->exit_sig.notify_all();
		lock.unlock();

		/* Make sure the saving is completely cancelled. Yes,
		 * we need to handle the save finish as well as the
		 * next connection might just be requesting a map. */
		WaitTillSaved();
	}

	/**
	 * Write a given number of bytes into the packets.
	 * @param to_write The bytes to write.
	 * @return Whether the socket is still open.
	 */
	bool Write(std::span<const uint8_t> to_write)
	{
		std::lock_guard<std::mutex> lock(this->mutex);

		/* We want to abort the saving when the socket is closed. */
		if (this->cs == nullptr) return false;

		if (this->current == nullptr) this->current = std::make_unique<Packet>(this->cs, PACKET_SERVER_MAP_DATA, TCP_MTU);

		this->total_size += to_write.size();
		while (!to_write.empty()) {
			to_write = this->current->Send_bytes(to_write);

			if (!this->current->CanWriteToPacket(1)) {
				this->packets.push_back(std::move(this->current));
				if (!to_write.empty()) this->current = std::make_unique<Packet>(this->cs, PACKET_SERVER_MAP_DATA, TCP_MTU);
			}
		}

		return true;
	}

	/**
	 * Prepare everything to finish writing the savegame.
	 * @return Whether the socket is still open.
	 */
	bool Finish()
	{
		std::lock_guard<std::mutex> lock(this->mutex);

		/* We want to abort the saving when the socket is closed. */
		if (this->cs == nullptr) return false;

		/* Make sure the last packet is flushed. */
		if (this->current != nullptr) this->packets.push_back(std::move(this->current));

		/* Add a packet stating that this is the end to the queue. */
		this->packets.push_back(std::make_unique<Packet>(this->cs, PACKET_SERVER_MAP_DONE));

		/* Fast-track the size to the client. */
		auto p = std::make_unique<Packet>(this->cs, PACKET_SERVER_MAP_SIZE);
		p->Send_uint32((uint32_t)this->total_size);
		this->packets.push_front(std::move(p));
		return true;
	}
};

/**
 * Create a new socket for the server side of the game connection.
 * @param s The socket to connect with.
 */
ServerNetworkGameSocketHandler::ServerNetworkGameSocketHandler(SOCKET s, uint32_t client_id) : NetworkGameSocketHandler(s, 1)
{
	this->server = this;
	this->outgoing = &this->outgoing_queue;
	this->client_id = static_cast<ClientID>(client_id);
	this->receive_limit = _settings_client.network.bytes_per_frame_burst;

	Debug(net, 9, "client[{}] status = INACTIVE", this->client_id);

	/* The Socket and Info pools need to be the same in size. After all,
	 * each Socket will be associated with at most one Info object. As
	 * such if the Socket was allocated the Info object can as well. */
	static_assert(NetworkClientSocketPool::MAX_SIZE == ClientPoolID::End().base());
}

/**
 * Clear everything related to this client.
 */
ServerNetworkGameSocketHandler::~ServerNetworkGameSocketHandler()
{
	openttd_rust_network_client_info_delete(this->GetInfo());

	if (_redirect_console_to_client == this->client_id) _redirect_console_to_client = INVALID_CLIENT_ID;
	OrderBackup::ResetUser(this->client_id);

	if (this->savegame != nullptr) {
		this->savegame->Destroy();
		this->savegame = nullptr;
	}

	InvalidateWindowData(WC_CLIENT_LIST, 0);
}

NetworkRecvStatus ServerNetworkGameSocketHandler::CloseConnection(NetworkRecvStatus status)
{
	OpenTTDSessionFrame frame;
	auto result = openttd_rust_network_server_close(&GetRustNetworkConnectionServices(), &GetRustNetworkFrameServices(), static_cast<OpenTTDNetworkGameSocket *>(this), status, &frame.network_actions);
	frame.Rethrow();
	return static_cast<NetworkRecvStatus>(result);
}

/**
 * Whether an connection is allowed or not at this moment.
 * @return true if the connection is allowed.
 */
/* static */ bool ServerNetworkGameSocketHandler::AllowConnection()
{
	extern uint8_t _network_clients_connected;
	bool accept = _network_clients_connected < MAX_CLIENTS;

	/* We can't go over the MAX_CLIENTS limit here. However, the
	 * pool must have place for all clients and ourself. */
	static_assert(NetworkClientSocketPool::MAX_SIZE == MAX_CLIENTS + 1);
	assert(!accept || ServerNetworkGameSocketHandler::CanAllocateItem());
	return accept;
}

/***********
 * Sending functions
 ************/

/** Send the client information about the server. */
NetworkRecvStatus ServerNetworkGameSocketHandler::SendGameInfo()
{
	Debug(net, 9, "client[{}] SendGameInfo()", this->client_id);

	auto p = std::make_unique<Packet>(this, PACKET_SERVER_GAME_INFO, TCP_MTU);
	SerializeNetworkGameInfo(*p, GetCurrentNetworkServerGameInfo());

	this->SendPacket(std::move(p));

	return NETWORK_RECV_STATUS_OKAY;
}

/**
 * Send an error to the client, and close its connection.
 * @param error The error to disconnect for.
 * @param reason In case of kicking a client, specifies the reason for kicking the client.
 */
NetworkRecvStatus ServerNetworkGameSocketHandler::SendError(NetworkErrorCode error, std::string_view reason)
{
	OpenTTDSessionFrame frame;
	auto result = openttd_rust_network_send_error(&GetRustNetworkConnectionServices(), &GetRustNetworkFrameServices(), static_cast<OpenTTDNetworkGameSocket *>(this), error, {reinterpret_cast<const uint8_t *>(reason.data()), reason.size()}, &frame.network_actions);
	frame.Rethrow();
	return static_cast<NetworkRecvStatus>(result);
}

/**
 * Get the IP address/hostname of the connected client.
 * @return The IP address.
 */
std::string_view ServerNetworkGameSocketHandler::GetClientIP()
{
	return this->client_address.GetHostname();
}

/** Update the server's NetworkServerGameInfo due to changes in settings. */
void NetworkServerUpdateGameInfo()
{
	if (_network_server) FillStaticNetworkServerGameInfo();
}

/**
 * Kick a single client.
 * @param client_id The client to kick.
 * @param reason In case of kicking a client, specifies the reason for kicking the client.
 */
void NetworkServerKickClient(ClientID client_id, std::string_view reason)
{
	if (client_id == CLIENT_ID_SERVER) return;
	NetworkClientSocket::GetByClientID(client_id)->SendError(NETWORK_ERROR_KICKED, reason);
}

/**
 * Ban, or kick, everyone joined from the given client's IP.
 * @param client_id The client to check for.
 * @param ban Whether to ban or kick.
 * @param reason In case of kicking a client, specifies the reason for kicking the client.
 */
uint NetworkServerKickOrBanIP(ClientID client_id, bool ban, std::string_view reason)
{
	return NetworkServerKickOrBanIP(NetworkClientSocket::GetByClientID(client_id)->GetClientIP(), ban, reason);
}

/**
 * Kick or ban someone based on an IP address.
 * @param ip The IP address/range to ban/kick.
 * @param ban Whether to ban or just kick.
 * @param reason In case of kicking a client, specifies the reason for kicking the client.
 */
uint NetworkServerKickOrBanIP(std::string_view ip, bool ban, std::string_view reason)
{
	/* Add address to ban-list */
	if (ban) {
		bool contains = false;
		for (const auto &iter : _network_ban_list) {
			if (RustBytesView(iter) == ip) {
				contains = true;
				break;
			}
		}
		if (!contains) openttd_rust_string_list_append(&_network_ban_list, RustByteSpan(ip));
	}

	uint n = 0;

	/* There can be multiple clients with the same IP, kick them all but don't kill the server,
	 * or the client doing the rcon. The latter can't be kicked because kicking frees closes
	 * and subsequently free the connection related instances, which we would be reading from
	 * and writing to after returning. So we would read or write data from freed memory up till
	 * the segfault triggers. */
	for (NetworkClientSocket *cs : NetworkClientSocket::Iterate()) {
		if (cs->client_id == CLIENT_ID_SERVER) continue;
		if (cs->client_id == _redirect_console_to_client) continue;
		if (cs->client_address.IsInNetmask(ip)) {
			NetworkServerKickClient(cs->client_id, reason);
			n++;
		}
	}

	return n;
}

/**
 * Get the public key of the client with the given id.
 * @param client_id The id of the client.
 * @return View of the public key, which is empty when the client does not exist.
 */
std::string_view NetworkGetPublicKeyOfClient(ClientID client_id)
{
	auto socket = NetworkClientSocket::GetByClientID(client_id);
	return socket == nullptr ? "" : socket->GetPeerPublicKey();
}

static_assert(CLIENT_ID_FIRST == 2 && COMPANY_NEW_COMPANY == CompanyID(254));
static_assert(NETWORK_REVISION_LENGTH == 33 && NETWORK_CLIENT_NAME_LENGTH == 25);
static_assert(NETWORK_ERROR_WRONG_REVISION == 8 && NETWORK_ERROR_FULL == 14 && NETWORK_ERROR_COMPANY_MISMATCH == 11);
static_assert(NETWORK_ERROR_INVALID_CLIENT_NAME == 20 && NETWORK_ERROR_NAME_IN_USE == 9 && NETWORK_ERROR_KICKED == 12 && NETWORK_ERROR_ILLEGAL_PACKET == 4);
static_assert(NETWORK_RECV_STATUS_CLIENT_QUIT == 4 && NETWORK_RECV_STATUS_SERVER_ERROR == 6);
static_assert(PACKET_SERVER_ERROR == 3 && PACKET_SERVER_ERROR_QUIT == 43 && PACKET_SERVER_QUIT == 41 && PACKET_SERVER_SHUTDOWN == 9 && PACKET_SERVER_NEWGAME == 8);
static_assert(PACKET_SERVER_WELCOME == 16 && PACKET_SERVER_WAIT == 19 && PACKET_SERVER_MAP_BEGIN == 20 && PACKET_SERVER_JOIN == 25);

extern uint8_t _network_clients_connected;

const OpenTTDNetworkConnectionServices &GetRustNetworkConnectionServices() noexcept
{
	static const OpenTTDNetworkConnectionServices services{
		.admin_chat = [](uint8_t action, uint8_t desttype, uint32_t client_id, OpenTTDByteSpan msg, int64_t data, bool from_admin) noexcept {
			NetworkAdminChat(static_cast<NetworkAction>(action), static_cast<DestType>(desttype), static_cast<ClientID>(client_id), RustByteSpanView(msg), data, from_admin);
		},
		.admin_client_update = [](const NetworkClientInfo *ci) noexcept { NetworkAdminClientUpdate(ci); },
		.admin_error = [](void *socket, uint8_t error) noexcept { NetworkAdminClientError(static_cast<NetworkClientSocket *>(socket)->client_id, static_cast<NetworkErrorCode>(error)); },
		.admin_joined = [](void *socket) noexcept { NetworkAdminClientInfo(static_cast<NetworkClientSocket *>(socket), true); },
		.admin_quit = [](void *socket) noexcept { NetworkAdminClientQuit(static_cast<NetworkClientSocket *>(socket)->client_id); },
		.admin_update = [](uint8_t freq) noexcept { NetworkAdminUpdate(static_cast<AdminUpdateFrequency>(freq)); },
		.auth = [](void *socket) noexcept -> const NetworkAuthenticationHandler * { return static_cast<NetworkClientSocket *>(socket)->authentication_handler.get(); },
		.auth_create = [](void *socket) noexcept { static_cast<NetworkClientSocket *>(socket)->authentication_handler = NetworkAuthenticationServerHandler::Create(&_password_provider, &_authorized_key_handler); },
		.clients_connected = &_network_clients_connected,
		.clients_on = &_network_game_info.clients_on,
		.enable_encryption = [](void *socket, const uint8_t *peer, void *receive, void *send) noexcept {
			auto *cs = static_cast<NetworkClientSocket *>(socket);
			cs->peer_public_key = FormatNetworkPublicKey(peer);
			cs->receive_encryption_handler = MakeNetworkEncryptionHandler(static_cast<OpenTTDAuthStream *>(receive));
			cs->send_encryption_handler = MakeNetworkEncryptionHandler(static_cast<OpenTTDAuthStream *>(send));
			cs->authentication_handler = nullptr;
		},
		.get_client_ip = [](void *socket) noexcept {
			std::string_view ip = static_cast<NetworkClientSocket *>(socket)->GetClientIP();
			return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(ip.data()), ip.size()};
		},
		.map_begin = [](void *socket) noexcept -> PacketWriter * {
			auto *writer = static_cast<NetworkClientSocket *>(socket)->savegame.get();
			/* TransferToNetworkQueue checks emptiness before locking. */
			if (writer->packets.empty()) return nullptr;
			writer->mutex.lock();
			return writer;
		},
		.map_create = [](void *socket) noexcept { WaitTillSaved(); static_cast<NetworkClientSocket *>(socket)->savegame = std::make_shared<PacketWriter>(static_cast<NetworkClientSocket *>(socket)); },
		.map_destroy = [](void *socket) noexcept { auto *cs = static_cast<NetworkClientSocket *>(socket); cs->savegame->Destroy(); cs->savegame = nullptr; },
		.map_end = [](PacketWriter *writer) noexcept { writer->mutex.unlock(); },
		.map_enqueue = [](PacketWriter *writer) noexcept { writer->cs->EnqueuePreparedPacket(std::move(writer->packets.front())); writer->packets.pop_front(); },
		.map_finish = [](void *writer) noexcept -> uint8_t { return (*static_cast<std::shared_ptr<PacketWriter> *>(writer))->Finish(); },
		.map_front = [](PacketWriter *writer) noexcept -> Packet * { return writer->packets.empty() ? nullptr : writer->packets.front().get(); },
		.map_release = [](void *writer) noexcept { delete static_cast<std::shared_ptr<PacketWriter> *>(writer); },
		.map_write = [](void *writer, OpenTTDByteSpan data) noexcept -> uint8_t { return (*static_cast<std::shared_ptr<PacketWriter> *>(writer))->Write({data.data, data.size}); },
		.peer_public_key = [](void *socket) noexcept {
			std::string_view key = static_cast<NetworkClientSocket *>(socket)->GetPeerPublicKey();
			return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(key.data()), key.size()};
		},
		.revision_compatible = [](void *revision) noexcept -> bool { return IsNetworkCompatibleVersion(*static_cast<std::string *>(revision)); },
		.send_game_info = [](void *socket) noexcept -> uint8_t { return static_cast<NetworkClientSocket *>(socket)->SendGameInfo(); },
	};
	return services;
}

#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkConnectionServices.hpp"
bool CheckAbi_network_connection() { return AbiServicesComplete(GetRustNetworkConnectionServices()); }

void RustNetworkCompleteActions(OpenTTDSessionFrame *frame)
{
	while (auto *socket = openttd_rust_network_actions_save(&frame->network_actions)) {
		if (openttd_rust_network_save_map(&GetRustNetworkConnectionServices(), new std::shared_ptr<PacketWriter>(static_cast<NetworkClientSocket *>(socket)->savegame)) == 0) UserError("network savedump failed");
		openttd_rust_network_actions_resume(&frame->network_actions);
	}
}
