/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network.cpp Base functions for networking support. */

#include "../stdafx.h"

#include "../strings_func.h"
#include "../command_func.h"
#include "../company_cmd.h"
#include "../timer/timer_game_tick.h"
#include "../timer/timer_game_economy.h"
#include "network_admin.h"
#include "network_client.h"
#include "network_query.h"
#include "network_server.h"
#include "network_content.h"
#include "core/http.h"
#include "network_udp.h"
#include "network_gamelist.h"
#include "network_base.h"
#include "network_coordinator.h"
#include "network_crypto.h"
#include "core/udp.h"
#include "network_gui.h"
#include "../console_func.h"
#include "../core/random_func.hpp"
#include "../window_func.h"
#include "../company_func.h"
#include "../company_base.h"
#include "../landscape_type.h"
#include "../rev.h"
#include "../core/pool_func.hpp"
#include "../gfx_func.h"
#include "../error.h"
#include "../misc_cmd.h"
#include "../core/string_builder.hpp"
#include "../rust/network_tcp_ffi.h"
#include "../rust/network_dispatch_ffi.h"
#include "../rust/network_frame_table.h"
#include "../rust/session_native.hpp"
#include "../rust/string_services.h"
#ifdef DEBUG_DUMP_COMMANDS
#	include "../fileio_func.h"
#	include "../core/string_consumer.hpp"
#endif
#include <charconv>

#include "table/strings.h"
#include "../rust/network_lifecycle_table.h"
#include "abi-table-tcp_connect.h"
#include "../rust/owned_bytes.h"

#include "../safeguards.h"

#ifdef DEBUG_DUMP_COMMANDS
/** Helper variable to make the dedicated server go fast until the (first) join.
 * Used to load the desync debug logs, i.e. for reproducing a desync.
 * There's basically no need to ever enable this, unless you really know what
 * you are doing, i.e. debugging a desync.
 * See docs/desync.md for details. */
bool _ddc_fastforward = true;
#endif /* DEBUG_DUMP_COMMANDS */

/** Make sure both pools have the same size. */
static_assert(ClientPoolID::End().base() == NetworkClientSocketPool::MAX_SIZE);

/* The place in PoolBase's registration, for PoolBase::Clean, of the clients' pool. */
static RustRecordPoolBase _networkclientinfo_pool_base(PoolType::NetworkClient, openttd_rust_network_client_info_pool());

bool _networking;         ///< are we in networking mode?
bool _network_server;     ///< network-server is active
bool _network_available;  ///< is network mode available?
bool _network_dedicated;  ///< are we a dedicated server?
bool _is_network_server;  ///< Does this client wants to be a network-server?
uint8_t _network_reconnect;             ///< Reconnect timeout

/** The amount of clients connected */
uint8_t _network_clients_connected = 0;

extern std::string GenerateUid(std::string_view subject);

/**
 * Return the client state given it's client-identifier
 * @param client_id the ClientID to search for
 * @return return a pointer to the corresponding NetworkClientSocket struct or nullptr when not found
 */
/* static */ ServerNetworkGameSocketHandler *ServerNetworkGameSocketHandler::GetByClientID(ClientID client_id)
{
	for (NetworkClientSocket *cs : NetworkClientSocket::Iterate()) {
		if (cs->client_id == client_id) return cs;
	}

	return nullptr;
}


/* Rust owns the keys: it adds and removes them, and frees them (network_type.rs). */
extern "C" {
uint8_t openttd_rust_authorized_keys_add(NetworkAuthorizedKeys *, OpenTTDByteSpan);
uint8_t openttd_rust_authorized_keys_remove(NetworkAuthorizedKeys *, OpenTTDByteSpan);
}

/**
 * Check whether the given key is contains in these authorized keys.
 * @param key The key to look for.
 * @return \c true when the key has been found, otherwise \c false.
 */
bool NetworkAuthorizedKeys::Contains(std::string_view key) const
{
	return std::ranges::any_of(*this, [key](const auto &value) { return StrEqualsIgnoreCase(RustBytesView(value), key); });
}

/**
 * Add the given key to the authorized keys, when it is not already contained.
 * @param key The key to add.
 * @return \c true when the key was added, \c false when the key already existed or the key was empty.
 */
bool NetworkAuthorizedKeys::Add(std::string_view key)
{
	return openttd_rust_authorized_keys_add(this, RustByteSpan(key)) != 0;
}

/**
 * Remove the given key from the authorized keys, when it is exists.
 * @param key The key to remove.
 * @return \c true when the key was removed, \c false when the key did not exist.
 */
bool NetworkAuthorizedKeys::Remove(std::string_view key)
{
	return openttd_rust_authorized_keys_remove(this, RustByteSpan(key)) != 0;
}

uint8_t NetworkSpectatorCount()
{
	uint8_t count = 0;

	for (const NetworkClientInfo *ci : _networkclientinfo_pool.Iterate()) {
		if (ci->client_playas == COMPANY_SPECTATOR) count++;
	}

	/* Don't count a dedicated server as spectator */
	if (_network_dedicated) count--;

	return count;
}

/* There was a non-recoverable error, drop back to the main menu with a nice
 *  error */
void ShowNetworkError(StringID error_string)
{
	_switch_mode = SM_MENU;
	ShowErrorMessage(GetEncodedString(error_string), {}, WL_CRITICAL);
}

/**
 * Retrieve the string id of an internal error number
 * @param err NetworkErrorCode
 * @return the StringID
 */
StringID GetNetworkErrorMsg(NetworkErrorCode err)
{
	/* List of possible network errors, used by
	 * PACKET_SERVER_ERROR and PACKET_CLIENT_ERROR */
	static const StringID network_error_strings[] = {
		STR_NETWORK_ERROR_CLIENT_GENERAL,
		STR_NETWORK_ERROR_CLIENT_DESYNC,
		STR_NETWORK_ERROR_CLIENT_SAVEGAME,
		STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST,
		STR_NETWORK_ERROR_CLIENT_PROTOCOL_ERROR,
		STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
		STR_NETWORK_ERROR_CLIENT_NOT_AUTHORIZED,
		STR_NETWORK_ERROR_CLIENT_NOT_EXPECTED,
		STR_NETWORK_ERROR_CLIENT_WRONG_REVISION,
		STR_NETWORK_ERROR_CLIENT_NAME_IN_USE,
		STR_NETWORK_ERROR_CLIENT_WRONG_PASSWORD,
		STR_NETWORK_ERROR_CLIENT_COMPANY_MISMATCH,
		STR_NETWORK_ERROR_CLIENT_KICKED,
		STR_NETWORK_ERROR_CLIENT_CHEATER,
		STR_NETWORK_ERROR_CLIENT_SERVER_FULL,
		STR_NETWORK_ERROR_CLIENT_TOO_MANY_COMMANDS,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_PASSWORD,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_COMPUTER,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_MAP,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_JOIN,
		STR_NETWORK_ERROR_CLIENT_INVALID_CLIENT_NAME,
		STR_NETWORK_ERROR_CLIENT_NOT_ON_ALLOW_LIST,
		STR_NETWORK_ERROR_CLIENT_NO_AUTHENTICATION_METHOD_AVAILABLE,
	};
	static_assert(lengthof(network_error_strings) == NETWORK_ERROR_END);

	if (err >= (ptrdiff_t)lengthof(network_error_strings)) err = NETWORK_ERROR_GENERAL;

	return network_error_strings[err];
}

/**
 * Converts a string to ip/port.
 *
 * Returns the IP part as a string view into the passed string. This view is
 * valid as long the passed connection string is valid. If there is no port
 * present in the connection string, the port reference will not be touched.
 *
 * @param connection_string The string with the connection data.
 * @param port              The port reference to set.
 * @return A std::string_view into the connection string with the (IP) address part.
 */
std::string_view ParseFullConnectionString(std::string_view connection_string, uint16_t &port)
{
	return connection_string.substr(0, openttd_rust_parse_full_connection_string({reinterpret_cast<const uint8_t *>(connection_string.data()), connection_string.size()}, &port));
}

/**
 * Handle the accepting of a connection to the server.
 * @param s The socket of the new connection.
 * @param address The address of the peer.
 */
/* static */ void ServerNetworkGameSocketHandler::AcceptConnection(SOCKET s, const NetworkAddress &address, uint32_t client_id)
{
	/* Register the login */
	_network_clients_connected++;

	ServerNetworkGameSocketHandler *cs = new ServerNetworkGameSocketHandler(s, client_id);
	cs->client_address = address; // Save the IP of the client

	InvalidateWindowData(WC_CLIENT_LIST, 0);
}

/**
 * Resets the pools used for network clients, and the admin pool if needed.
 * @param close_admins Whether the admin pool has to be cleared as well.
 */
static void InitializeNetworkPools(bool close_admins = true)
{
	PoolTypes to_clean{PoolType::NetworkClient};
	if (close_admins) to_clean.Set(PoolType::NetworkAdmin);
	PoolBase::Clean(to_clean);
}


/* Initializes the network (cleans sockets and stuff) */
static void NetworkInitialize(bool close_admins = true)
{
	openttd_rust_network_initialize(&GetRustNetworkLifecycleServices(), &GetRustNetworkFrameServices(), close_admins);
}

/**
 * Query a server to fetch the game-info.
 * @param connection_string the address to query.
 */
void NetworkQueryServer(std::string_view connection_string)
{
	if (!_network_available) return;

	Debug(net, 9, "NetworkQueryServer(): connection_string={}", connection_string);

	/* Mark the entry as refreshing, so the GUI can show the refresh is pending. */
	NetworkGame *item = NetworkGameListAddItem(connection_string);
	item->refreshing = true;

	openttd_rust_tcp_connecter_create_query(RustByteSpan(connection_string));
}

/**
 * Validates an address entered as a string and adds the server to
 * the list. If you use this function, the games will be marked
 * as manually added.
 * @param connection_string The IP:port of the server to add.
 * @param manually Whether the enter should be marked as manual added.
 * @param never_expire Whether the entry can expire (removed when no longer found in the public listing).
 * @return The entry on the game list.
 */
NetworkGame *NetworkAddServer(std::string_view connection_string, bool manually, bool never_expire)
{
	if (connection_string.empty()) return nullptr;

	/* Ensure the item already exists in the list */
	NetworkGame *item = NetworkGameListAddItem(connection_string);
	if (item->info.server_name.empty()) {
		ClearGRFConfigList(item->info.grfconfig);
		item->info.server_name = connection_string;

		UpdateNetworkGameWindow();

		NetworkQueryServer(connection_string);
	}

	if (manually) item->manually = true;
	if (never_expire) item->version = INT32_MAX;

	return item;
}

/**
 * Get the addresses to bind to.
 * @param addresses the list to write to.
 * @param port the port to bind to.
 */
void GetBindAddresses(NetworkAddressList *addresses, uint16_t port)
{
	for (const auto &iter : _network_bind_list) {
		addresses->emplace_back(RustBytesView(iter), port);
	}

	/* No address, so bind to everything. */
	if (addresses->empty()) {
		addresses->emplace_back("", port);
	}
}

/* Generates the list of manually added hosts from NetworkGame and
 * dumps them into the array _network_host_list. This array is needed
 * by the function that generates the config file. */
void NetworkRebuildHostList()
{
	std::vector<OpenTTDByteSpan> hosts;
	for (const auto &item : _network_game_list) {
		if (item->manually) hosts.push_back(RustByteSpan(item->connection_string));
	}
	openttd_rust_string_list_assign(&_network_host_list, hosts.data(), hosts.size());
}

/**
 * Join a client to the server at with the given connection string.
 * The default for the passwords is \c nullptr. When the server needs a
 * password and none is given, the user is asked to enter the password in the GUI.
 * This function will return false whenever some information required to join is not
 * correct such as the company number or the client's name, or when there is not
 * networking avalabile at all. If the function returns false the connection with
 * the existing server is not disconnected.
 * It will return true when it starts the actual join process, i.e. when it
 * actually shows the join status window.
 *
 * @param connection_string     The IP address, port and company number to join as.
 * @param default_company       The company number to join as when none is given.
 * @param join_server_password  The password for the server.
 * @return Whether the join has started.
 */
bool NetworkClientConnectGame(std::string_view connection_string, CompanyID default_company, const std::string &join_server_password)
{
	std::string resolved;
	OpenTTDSessionFrame frame;
	auto result = openttd_rust_network_connect_game(&GetRustNetworkLifecycleServices(), &GetRustNetworkFrameServices(), &GetRustSessionServices(), {reinterpret_cast<const uint8_t *>(connection_string.data()), connection_string.size()}, default_company.base(), &join_server_password, &resolved, &frame.network_actions);
	frame.Rethrow();
	return result != 0;
}

/**
 * We want to disconnect from the host/clients.
 * @param close_admins Whether the admin sockets need to be closed as well.
 */
void NetworkDisconnect(bool close_admins)
{
	OpenTTDSessionFrame frame;
	openttd_rust_network_disconnect(&GetRustNetworkLifecycleServices(), &GetRustNetworkFrameServices(), close_admins, &frame.network_actions);
	frame.Rethrow();
}

/**
 * We have to do some (simple) background stuff that runs normally,
 * even when we are not in multiplayer. For example stuff needed
 * for finding servers or downloading content.
 */
void NetworkBackgroundLoop()
{
	_network_content_client.SendReceive();
	_network_coordinator_client.SendReceive();
	openttd_rust_tcp_connecter_check_callbacks();
	NetworkHTTPSocketHandler::HTTPReceive();
	QueryNetworkGameSocketHandler::SendReceive();
	NetworkGameSocketHandler::ProcessDeferredDeletions();

	NetworkBackgroundUDPLoop();
}

/** Replay commands.log; only with DEBUG_DUMP_COMMANDS. */
static void NetworkReplayCommands()
{
#ifdef DEBUG_DUMP_COMMANDS
	/* Loading of the debug commands from -ddesync>=1 */
	static auto f = FioFOpenFile("commands.log", "rb", SAVE_DIR);
	static TimerGameEconomy::Date next_date(0);
	static uint32_t next_date_fract;
	/** A replayed command, injected through NetworkSendCommand. */
	struct DumpedCommand {
		CompanyID company = CompanyID::Invalid();
		Commands cmd{};
		StringID err_msg{};
		CommandDataBuffer data{};
	};
	static DumpedCommand *cp = nullptr;
	static bool check_sync_state = false;
	static uint32_t sync_state[2];
	if (!f.has_value() && next_date == 0) {
		Debug(desync, 0, "Cannot open commands.log");
		next_date = TimerGameEconomy::Date(1);
	}

	while (f.has_value() && !feof(*f)) {
		if (TimerGameEconomy::date == next_date && TimerGameEconomy::date_fract == next_date_fract) {
			if (cp != nullptr) {
				NetworkSendCommand(cp->cmd, cp->err_msg, nullptr, cp->company, cp->data);
				Debug(desync, 0, "Injecting: {:08x}; {:02x}; {:02x}; {:08x}; {} ({})", TimerGameEconomy::date, TimerGameEconomy::date_fract, _current_company.base(), cp->cmd, FormatArrayAsHex(cp->data), GetCommandName(cp->cmd));
				delete cp;
				cp = nullptr;
			}
			if (check_sync_state) {
				if (sync_state[0] == _random.state[0] && sync_state[1] == _random.state[1]) {
					Debug(desync, 0, "Sync check: {:08x}; {:02x}; match", TimerGameEconomy::date, TimerGameEconomy::date_fract);
				} else {
					Debug(desync, 0, "Sync check: {:08x}; {:02x}; mismatch expected {{{:08x}, {:08x}}}, got {{{:08x}, {:08x}}}",
								TimerGameEconomy::date, TimerGameEconomy::date_fract, sync_state[0], sync_state[1], _random.state[0], _random.state[1]);
					NOT_REACHED();
				}
				check_sync_state = false;
			}
		}

		/* Skip all entries in the command-log till we caught up with the current game again. */
		if (TimerGameEconomy::date > next_date || (TimerGameEconomy::date == next_date && TimerGameEconomy::date_fract > next_date_fract)) {
			Debug(desync, 0, "Skipping to next command at {:08x}:{:02x}", next_date, next_date_fract);
			if (cp != nullptr) {
				delete cp;
				cp = nullptr;
			}
			check_sync_state = false;
		}

		if (cp != nullptr || check_sync_state) break;

		char buff[4096];
		if (fgets(buff, lengthof(buff), *f) == nullptr) break;

		StringConsumer consumer{std::string_view{buff}};
		/* Ignore the "[date time] " part of the message */
		if (consumer.ReadCharIf('[')) {
			consumer.SkipUntilChar(']', StringConsumer::SKIP_ONE_SEPARATOR);
			consumer.SkipCharIf(' ');
		}

		if (consumer.ReadIf("cmd: ")
#ifdef DEBUG_FAILED_DUMP_COMMANDS
			|| consumer.ReadIf("cmdf: ")
#endif
			) {
			cp = new DumpedCommand();
			next_date = TimerGameEconomy::Date(consumer.ReadIntegerBase<uint32_t>(16));
			bool valid = consumer.ReadIf("; ");
			next_date_fract = consumer.ReadIntegerBase<uint32_t>(16);
			valid &= consumer.ReadIf("; ");
			cp->company = static_cast<CompanyID>(consumer.ReadIntegerBase<uint16_t>(16));
			valid &= consumer.ReadIf("; ");
			cp->cmd = static_cast<Commands>(consumer.ReadIntegerBase<uint32_t>(16));
			valid &= consumer.ReadIf("; ");
			cp->err_msg = consumer.ReadIntegerBase<uint32_t>(16);
			valid &= consumer.ReadIf("; ");
			auto args = consumer.ReadUntilChar(' ', StringConsumer::SKIP_ONE_SEPARATOR);
			assert(valid);

			/* Parse command data. */
			cp->data.clear();
			for (size_t i = 0; i + 1 < args.size(); i += 2) {
				uint8_t e = 0;
				std::from_chars(args.data() + i, args.data() + i + 2, e, 16);
				cp->data.push_back(e);
			}
		} else if (consumer.ReadIf("join: ")) {
			/* Manually insert a pause when joining; this way the client can join at the exact right time. */
			next_date = TimerGameEconomy::Date(consumer.ReadIntegerBase<uint32_t>(16));
			bool valid = consumer.ReadIf("; ");
			next_date_fract = consumer.ReadIntegerBase<uint32_t>(16);
			assert(valid);
			Debug(desync, 0, "Injecting pause for join at {:08x}:{:02x}; please join when paused", next_date, next_date_fract);
			cp = new DumpedCommand();
			cp->company = COMPANY_SPECTATOR;
			cp->cmd = CMD_PAUSE;
			cp->data = EndianBufferWriter<>::FromValue(CommandTraits<CMD_PAUSE>::Args{ PauseMode::Normal, true });
			_ddc_fastforward = false;
		} else if (consumer.ReadIf("sync: ")) {
			next_date = TimerGameEconomy::Date(consumer.ReadIntegerBase<uint32_t>(16));
			bool valid = consumer.ReadIf("; ");
			next_date_fract = consumer.ReadIntegerBase<uint32_t>(16);
			valid &= consumer.ReadIf("; ");
			sync_state[0] = consumer.ReadIntegerBase<uint32_t>(16);
			valid &= consumer.ReadIf("; ");
			sync_state[1] = consumer.ReadIntegerBase<uint32_t>(16);
			assert(valid);
			check_sync_state = true;
		} else if (consumer.ReadIf("msg: ") || consumer.ReadIf("client: ") ||
					consumer.ReadIf("load: ") || consumer.ReadIf("save: ") ||
					consumer.ReadIf("warning: ")) {
			/* A message that is not very important to the log playback, but part of the log. */
#ifndef DEBUG_FAILED_DUMP_COMMANDS
		} else if (consumer.ReadIf("cmdf: ")) {
			Debug(desync, 0, "Skipping replay of failed command: {}", consumer.Read(StringConsumer::npos));
#endif
		} else {
			/* Can't parse a line; what's wrong here? */
			Debug(desync, 0, "Trying to parse: {}", consumer.Read(StringConsumer::npos));
			NOT_REACHED();
		}
	}
	if (f.has_value() && feof(*f)) {
		Debug(desync, 0, "End of commands.log");
		f.reset();
	}
#endif /* DEBUG_DUMP_COMMANDS */
}

static_assert(std::is_same_v<std::chrono::steady_clock::duration, std::chrono::nanoseconds>); // network_frame.rs now
static_assert(PACKET_SERVER_FRAME == 26 && PACKET_CLIENT_ACK == 27 && PACKET_SERVER_SYNC == 28);
static_assert(NetworkClientSocket::STATUS_INACTIVE == 0 && NetworkClientSocket::STATUS_AUTH_GAME == 1 && NetworkClientSocket::STATUS_IDENTIFY == 2);
static_assert(NetworkClientSocket::STATUS_NEWGRFS_CHECK == 3 && NetworkClientSocket::STATUS_AUTHORIZED == 4 && NetworkClientSocket::STATUS_MAP_WAIT == 5);
static_assert(NetworkClientSocket::STATUS_MAP == 6 && NetworkClientSocket::STATUS_DONE_MAP == 7 && NetworkClientSocket::STATUS_PRE_ACTIVE == 8);
static_assert(NetworkClientSocket::STATUS_ACTIVE == 9 && NetworkClientSocket::STATUS_END == 10);
static_assert(NETWORK_ERROR_NOT_AUTHORIZED == 6 && NETWORK_ERROR_TIMEOUT_PASSWORD == 16 && NETWORK_ERROR_TIMEOUT_COMPUTER == 17);
static_assert(NETWORK_ERROR_TIMEOUT_MAP == 18 && NETWORK_ERROR_TIMEOUT_JOIN == 19);
static_assert(NETWORK_RECV_STATUS_OKAY == 0 && NETWORK_RECV_STATUS_MALFORMED_PACKET == 5);

const OpenTTDNetworkFrameServices &GetRustNetworkFrameServices() noexcept
{
	static const OpenTTDNetworkFrameServices services{
		.admins_receive = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { ServerNetworkAdminSocketHandler::Receive(); }); },
		.admins_send = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { ServerNetworkAdminSocketHandler::Send(); }); },
		.auth_owner = [](const NetworkAuthenticationHandler *owner) noexcept { return owner->GetRustHandler(); },
		.client = &GetRustNetworkClientServices(),
		.client_game = []() noexcept -> OpenTTDNetworkGameSocket * { return ClientNetworkGameSocketHandler::my_client; },
		.command = &GetRustNetworkCommandServices(),
		.connection = &GetRustNetworkConnectionServices(),
		.dispatch = &GetRustNetworkDispatchServices(),
		.lifecycle = &GetRustNetworkLifecycleServices(),
		/* Execute script for, e.g. MOTD */
		.packet = &Packet::Services(),
		.query_close = [](void *game, uint8_t result) noexcept -> uint8_t { return static_cast<NetworkGameSocketHandler *>(game)->CloseConnection(static_cast<NetworkRecvStatus>(result)); },
		.replay_commands = []() noexcept { NetworkReplayCommands(); },
		.server_accept = [](OpenTTDSessionFrame *f, uint32_t client_id) noexcept {
			return SessionException(f, [&] { auto &accepted = *f->socket_accept; NetworkClientSocket::AcceptConnection(accepted.first, accepted.second, client_id); f->socket_accept.reset(); });
		},
		.server_accept_next = [](OpenTTDSessionFrame *f) noexcept {
			bool ready = false;
			if (!SessionException(f, [&] { auto &accepted = f->socket_accept.emplace(); accepted.first = NetworkClientSocket::AcceptReady(f->socket_poll->first, f->socket_listener, accepted.second); ready = accepted.first != INVALID_SOCKET; })) return to_underlying(OpenTTDNetworkPoll::Exception);
			return to_underlying(ready ? OpenTTDNetworkPoll::Ready : OpenTTDNetworkPoll::Error);
		},
		.server_poll = [](OpenTTDSessionFrame *f) noexcept {
			bool ready = false;
			if (!SessionException(f, [&] { auto &sets = f->socket_poll.emplace(); f->socket_listener = 0; ready = NetworkClientSocket::SelectReceive(sets.first, sets.second); })) return to_underlying(OpenTTDNetworkPoll::Exception);
			return to_underlying(ready ? OpenTTDNetworkPoll::Ready : OpenTTDNetworkPoll::Error);
		},
		.server_poll_client = [](OpenTTDSessionFrame *f, OpenTTDNetworkGameSocket *game) noexcept {
			auto *socket = static_cast<NetworkGameSocketHandler *>(game->game);
			auto &sets = *f->socket_poll;
			socket->writable = !!FD_ISSET(socket->sock, &sets.second);
			return FD_ISSET(socket->sock, &sets.first) != 0;
		},
		.server_poll_end = [](OpenTTDSessionFrame *f) noexcept { f->socket_accept.reset(); f->socket_poll.reset(); },
		.socket_delete = RustDeleteNetworkSocket,
		.tcp = &GetRustNetworkTcpServices(),
		.text_reset = [](void *text) noexcept { *static_cast<std::string *>(text) = {}; },
	};
	return services;
}

#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkFrameServices.hpp"
bool CheckAbi_network_frame()
{
	return AbiServicesComplete(GetRustNetworkFrameServices());
}

/** This tries to launch the network for a given OS */
void NetworkStartUp()
{
	Debug(net, 3, "Starting network");

	/* Network is available */
	_network_available = NetworkCoreInitialize();
	_network_dedicated = false;

	_network_game_info = {};

	NetworkInitialize();
	NetworkUDPInitialize();
	Debug(net, 3, "Network online, multiplayer available");
	openttd_rust_network_find_broadcast_ips();
	std::string_view revision = GetNetworkRevisionString();
	openttd_rust_http_initialize({reinterpret_cast<const uint8_t *>(revision.data()), revision.size()});
}

/** This shuts the network down */
void NetworkShutDown()
{
	NetworkDisconnect();
	openttd_rust_http_uninitialize();
	NetworkUDPClose();

	Debug(net, 3, "Shutting down network");

	_network_available = false;

	NetworkCoreShutdown();
}

static_assert(CMD_RENAME_PRESIDENT == 63 && CMD_COMPANY_ALLOW_LIST_CTRL == 91 && CALCA_ADD == 0);
const OpenTTDNetworkLifecycleServices &GetRustNetworkLifecycleServices() noexcept
{
	static_assert(SERVER_GAME_TYPE_LOCAL == 0 && CLIENT_ID_SERVER == 1);
	static const OpenTTDNetworkLifecycleServices services{
		.admins_close = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::Iterate()) {
				as->CloseConnection(true);
			}
		},
		.admins_newgame = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::IterateActive()) {
				as->SendNewGame();
				as->SendPackets();
			}
		},
		.admins_shutdown = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::IterateActive()) {
				as->SendShutdown();
				as->SendPackets();
			}
		},
		.admins_welcome = []() noexcept { ServerNetworkAdminSocketHandler::WelcomeAll(); },
		.auth_client_key = []() noexcept {
			std::string secret_key{RustBytesView(_settings_client.network.client_secret_key)};
			std::string public_key{RustBytesView(_settings_client.network.client_public_key)};
			NetworkAuthenticationClientHandler::EnsureValidSecretKeyAndUpdatePublicKey(secret_key, public_key);
			RustBytesAssign(_settings_client.network.client_secret_key, secret_key);
			RustBytesAssign(_settings_client.network.client_public_key, public_key);
		},
		.close_admin_listeners = []() noexcept { ServerNetworkAdminSocketHandler::CloseListeners(); },
		.close_client_listeners = []() noexcept { ServerNetworkGameSocketHandler::CloseListeners(); },
		.connect_text_begin = [](OpenTTDSessionFrame *f, bool resolved) noexcept -> void * {
			if (!f->reconnect) f->reconnect.emplace();
			return resolved ? &f->reconnect->second : &f->reconnect->first;
		},
		.connect_text_end = [](OpenTTDSessionFrame *f) noexcept { f->reconnect.reset(); },
		.coordinator_close_client = []() noexcept { _network_coordinator_client.CloseAllConnections(); },
		.coordinator_close_server = []() noexcept { _network_coordinator_client.CloseConnection(); },
		.coordinator_register = []() noexcept { _network_coordinator_client.Register(); },
		.fill_game_info = []() noexcept { FillStaticNetworkServerGameInfo(); },
		.initialize_pools = [](bool close_admins) noexcept { InitializeNetworkPools(close_admins); },
		.join_connection = []() noexcept -> OpenTTDByteSpan { const auto &connection = _network_join.connection_string; return {reinterpret_cast<const uint8_t *>(connection.data()), connection.size()}; },
		.listen_admins = [](uint16_t port) noexcept -> bool { return ServerNetworkAdminSocketHandler::Listen(port); },
		.listen_clients = [](uint16_t port) noexcept -> bool { return ServerNetworkGameSocketHandler::Listen(port); },
		.set_join_info = [](void *resolved, uint8_t company, const void *password) noexcept {
			_network_join.connection_string = std::move(*static_cast<std::string *>(resolved));
			_network_join.company = CompanyID(company);
			_network_join.server_password = *static_cast<const std::string *>(password);
		},
		.set_network_server = RustSetNetworkServer,
		.set_networking = RustSetNetworking,
		.udp_initialize = []() noexcept { NetworkUDPInitialize(); },
		.udp_listen = []() noexcept { NetworkUDPServerListen(); },
		.update_game_info = []() noexcept { NetworkServerUpdateGameInfo(); },
	};
	return services;
}

const OpenTTDTcpConnecterServices &GetRustTcpConnecterServices() noexcept
{
	static const OpenTTDTcpConnecterServices services{
		.client_connected = [](intptr_t s, OpenTTDByteSpan connection_string) noexcept {
			_networking = true;
			_network_own_client_id = ClientID{};
			new ClientNetworkGameSocketHandler(static_cast<SOCKET>(s), std::string{RustByteSpanView(connection_string)});
			IConsoleCmdExec("exec scripts/on_client.scr 0");
			NetworkClient_Connected();
		},
		.connect_to_server = [](OpenTTDByteSpan invite_code, TCPServerConnecter *connecter) noexcept { _network_coordinator_client.ConnectToServer(RustByteSpanView(invite_code), connecter); },
		.destroy = [](TCPConnecter *connecter) noexcept { delete connecter; },
		.on_connect = [](TCPConnecter *connecter, intptr_t s) noexcept { connecter->OnConnect(static_cast<SOCKET>(s)); },
		.on_failure = [](TCPConnecter *connecter) noexcept { connecter->OnFailure(); },
		.query_connected = [](intptr_t s, OpenTTDByteSpan connection_string) noexcept {
			QueryNetworkGameSocketHandler::QueryServer(static_cast<SOCKET>(s), RustByteSpanView(connection_string));
		},
		.query_failed = [](OpenTTDByteSpan connection_string) noexcept {
			NetworkGame *item = NetworkGameListAddItem(RustByteSpanView(connection_string));
			item->status = NGLS_OFFLINE;
			item->refreshing = false;

			UpdateNetworkGameWindow();
		},
	};
	return services;
}
/* The timers register while the statics are made, as those of C++ do. */
[[maybe_unused]] static const bool _rust_network_timers_registered = (openttd_rust_network_register_timers(), true);
[[maybe_unused]] static const bool _rust_tcp_connecter_bound = (openttd_rust_tcp_connecter_bind(&GetRustTcpConnecterServices()), true);

#include "abi-visit-OpenTTDNetworkLifecycleServices.hpp"
#include "abi-visit-OpenTTDTcpConnecterServices.hpp"
bool CheckAbi_network_lifecycle() { return AbiServicesComplete(GetRustNetworkLifecycleServices()); }
bool CheckAbi_tcp_connect() { return AbiServicesComplete(GetRustTcpConnecterServices()); }
