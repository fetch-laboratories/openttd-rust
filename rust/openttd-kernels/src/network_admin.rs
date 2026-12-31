/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_admin.cpp`: server part of the admin network protocol. The admins' sockets and
//! their pool, their listener, what they are sent and what they send, and the notifications of the
//! rest of the game. `tcp_admin.rs` has the protocol's vocabulary and hands each packet to its
//! function here.
//!
//! Safety contract: a `*mut ServerNetworkAdminSocketHandler` names a live record of the pool, which
//! does not move until its deletion. The game-state mutex serializes every access. Closing an admin
//! deletes it at once, so the record is freed memory afterwards: a function that may close its
//! admin says so by a status other than `NETWORK_RECV_STATUS_OKAY`, and no caller touches the
//! record behind one. A walk looks each admin up when it reaches it, so its body may delete the one
//! it visits. No borrow of a record spans a console command, a deletion or a call that prints.
//! Sending a packet only queues it. Each `SAFETY` line below cites this contract.

use crate::address::{NetworkAddress, SocketList};
use crate::auth;
use crate::company::CompanyRef;
use crate::company_type::CompanyID;
use crate::console::{self, Threw};
use crate::console_func::{iconsole_cmd_exec, is_valid_console_colour};
use crate::debug::{Bytes, debug, debug_reconsider_send_remote_messages};
use crate::game_state::GameState;
use crate::gfx_type::TextColour;
use crate::map_func::World;
use crate::math::ceil_div;
use crate::misc::steady_clock_nanoseconds;
use crate::network::network_dedicated;
use crate::network_base::ClientInfoRef;
use crate::network_command::CommandPacket;
use crate::network_config::{
    COMPAT_MTU, NETWORK_CHAT_LENGTH, NETWORK_CLIENT_NAME_LENGTH, NETWORK_GAME_ADMIN_VERSION,
    NETWORK_GAMESCRIPT_JSON_LENGTH, NETWORK_PASSWORD_LENGTH, NETWORK_RCONCOMMAND_LENGTH,
    NETWORK_REVISION_LENGTH,
};
use crate::network_core;
use crate::network_crypto::{
    NetworkAuthenticationMethod, NetworkAuthenticationMethodMask, ResponseResult,
};
use crate::network_frame::{packet_recv_text, packet_send_string};
use crate::network_internal::get_network_error_msg;
use crate::network_server::{self, network_get_company_stats};
use crate::network_socket::{self as socket, GameSocket};
use crate::network_tcp::{self, CloseConnection, NetworkTCPSocketHandler};
use crate::network_type::{
    AdminID, ClientID, DestType, NetworkAction, NetworkErrorCode, NetworkRecvStatus,
};
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::AF_UNSPEC;
use crate::packet::{self, PacketType, State as PacketState};
use crate::pool::{PoolCore, RecordPool};
use crate::random_func::random_bytes_with_fallback;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::script_event::ScriptTextEvent;
use crate::services::ByteSpan;
use crate::session::{Frame, Services as Session};
use crate::settings_type::{settings_client, settings_game};
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{STR_COMPANY_NAME, STR_PRESIDENT_NAME};
use crate::tcp_admin::{
    self, AdminCompanyRemoveReason, AdminStatus, AdminUpdateFrequencies, AdminUpdateFrequency,
    AdminUpdateType, PacketAdminType, close_connection,
};
use crate::tcp_listen::{self, TCPListenHandler};
use crate::timer_game_calendar::convert_ymd_to_date;
use crate::timer_game_common::calendar_date;

/* This file handles all the admin network commands. */

/// `ADMIN_UPDATE_END`, as the bound of an array.
const ADMIN_UPDATE_END: usize = AdminUpdateType::ADMIN_UPDATE_END.to_underlying() as usize;

/// `ServerNetworkAdminSocketHandler`, with its base `NetworkAdminSocketHandler`: class for handling
/// the server side of the admin connection.
///
/// The fields are dropped in the original's order of destruction: those of the class, the last one
/// first, those of its base, and then the TCP record, which closes the connection.
pub struct ServerNetworkAdminSocketHandler {
    /// Address of the admin. The original stores it too, and reads it nowhere.
    address: NetworkAddress,
    /// Time of connection, in nanoseconds of the steady clock.
    connect_time: i64,
    /// Admin requested update intervals.
    update_frequency: [AdminUpdateFrequencies; ADMIN_UPDATE_END],
    /// The handler for the authentication.
    authentication_handler: Option<Box<auth::Handler>>,
    /// Status of this admin.
    status: AdminStatus,
    /// Version string of the admin.
    admin_version: Vec<u8>,
    /// Name of the admin.
    admin_name: Vec<u8>,
    /// The base `NetworkTCPSocketHandler`.
    tcp: NetworkTCPSocketHandler,
    /// `PoolItem::index`: the admin's slot.
    index: AdminID,
}

crate::pool::pool_record!(
    ServerNetworkAdminSocketHandler,
    AdminID(u8),
    "NetworkAdminSocket",
    2
);

/// `_networkadminsocket_pool`: the pool with sockets/clients.
static NETWORK_ADMIN_SOCKET_POOL: RecordPool<ServerNetworkAdminSocketHandler> = RecordPool::new();

/// `_networkadminsocket_pool`, for its place in C++'s `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_admin_socket_pool() -> *mut PoolCore {
    NETWORK_ADMIN_SOCKET_POOL.core()
}

/// `ADMIN_AUTHORISATION_TIMEOUT`: the timeout for authorisation of the client, in seconds.
const ADMIN_AUTHORISATION_TIMEOUT: i64 = 10;
const NANOSECONDS_PER_SECOND: i64 = 1_000_000_000;

/// The set of these frequencies.
const fn frequencies(of: &[AdminUpdateFrequency]) -> AdminUpdateFrequencies {
    let mut set = AdminUpdateFrequencies::EMPTY;
    let mut i = 0;
    while i < of.len() {
        set = set.set(of[i]);
        i += 1;
    }
    set
}

/// `_admin_update_type_frequencies`: frequencies, which may be registered for a certain update
/// type.
const ADMIN_UPDATE_TYPE_FREQUENCIES: [AdminUpdateFrequencies; ADMIN_UPDATE_END] = {
    use AdminUpdateFrequency as F;
    const AUTOMATIC: AdminUpdateFrequencies = frequencies(&[F::Automatic]);
    const POLL_AUTOMATIC: AdminUpdateFrequencies = frequencies(&[F::Poll, F::Automatic]);
    const PERIODS: AdminUpdateFrequencies =
        frequencies(&[F::Poll, F::Weekly, F::Monthly, F::Quarterly, F::Annually]);
    [
        PERIODS.set(F::Daily),   // ADMIN_UPDATE_DATE
        POLL_AUTOMATIC,          // ADMIN_UPDATE_CLIENT_INFO
        POLL_AUTOMATIC,          // ADMIN_UPDATE_COMPANY_INFO
        PERIODS,                 // ADMIN_UPDATE_COMPANY_ECONOMY
        PERIODS,                 // ADMIN_UPDATE_COMPANY_STATS
        AUTOMATIC,               // ADMIN_UPDATE_CHAT
        AUTOMATIC,               // ADMIN_UPDATE_CONSOLE
        frequencies(&[F::Poll]), // ADMIN_UPDATE_CMD_NAMES
        AUTOMATIC,               // ADMIN_UPDATE_CMD_LOGGING
        AUTOMATIC,               // ADMIN_UPDATE_GAMESCRIPT
    ]
};

record_accessors! {
    this: ServerNetworkAdminSocketHandler => this;
    @private get connect_time: i64;
    @private get index: AdminID;
    /// `GetAdminStatus`: get the status of the admin.
    @private both status, set_status: AdminStatus;
}

/// The base `NetworkTCPSocketHandler` of the admin.
#[expect(unsafe_code, reason = "the address of a field of the live record")]
pub(crate) fn tcp(this: *mut ServerNetworkAdminSocketHandler) -> *mut NetworkTCPSocketHandler {
    // SAFETY: The module's contract; no reference is formed.
    unsafe { &raw mut (*this).tcp }
}

/// `this->update_frequency[type]`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn update_frequency(
    this: *mut ServerNetworkAdminSocketHandler,
    r#type: AdminUpdateType,
) -> AdminUpdateFrequencies {
    let index = usize::from(r#type.to_underlying());
    read_field!(this, update_frequency[index])
}

/// `admin_name` and `admin_version`.
///
/// # Safety
/// `this` is a live admin, whose name does not change while the returned bytes are borrowed.
#[expect(unsafe_code, reason = "borrows the live record's texts")]
pub(crate) unsafe fn name_and_version<'a>(
    this: *const ServerNetworkAdminSocketHandler,
) -> (&'a [u8], &'a [u8]) {
    // SAFETY: The caller's contract.
    unsafe { (&(*this).admin_name, &(*this).admin_version) }
}

/// A live admin as its debug lines name it: `'{}' ({})` of its name and its version.
pub(crate) struct NameAndVersion(pub(crate) *const ServerNetworkAdminSocketHandler);
impl std::fmt::Display for NameAndVersion {
    #[expect(unsafe_code, reason = "borrows the live record's texts")]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // SAFETY: The module's contract; the borrow ends with the text that is made here.
        let (name, version) = unsafe { name_and_version(self.0) };
        write!(f, "'{}' ({})", Bytes(name), Bytes(version))
    }
}

/// `this->admin_name = name`.
#[expect(unsafe_code, reason = "stores to the live record")]
fn set_admin_name(this: *mut ServerNetworkAdminSocketHandler, name: Vec<u8>) {
    // SAFETY: The module's contract: nothing borrows the old text.
    unsafe { (*this).admin_name = name };
}

/// `this->admin_version = version`.
#[expect(unsafe_code, reason = "stores to the live record")]
fn set_admin_version(this: *mut ServerNetworkAdminSocketHandler, version: Vec<u8>) {
    // SAFETY: The module's contract: nothing borrows the old text.
    unsafe { (*this).admin_version = version };
}

/// `this->admin_name.empty() || this->admin_version.empty()`.
#[expect(unsafe_code, reason = "borrows the live record's texts")]
fn lacks_name_or_version(this: *mut ServerNetworkAdminSocketHandler) -> bool {
    // SAFETY: The module's contract; the borrow ends with the tests.
    let (name, version) = unsafe { name_and_version(this) };
    name.is_empty() || version.is_empty()
}

/// `this->authentication_handler`, or null while the admin has none.
#[expect(unsafe_code, reason = "borrows the live record's handler")]
fn authentication_handler(this: *mut ServerNetworkAdminSocketHandler) -> *mut auth::Handler {
    // SAFETY: The module's contract; the borrow ends here, and the handler stays in its box.
    unsafe { (*this).authentication_handler.as_deref_mut() }
        .map_or(std::ptr::null_mut(), |handler| &raw mut *handler)
}

/// `this->authentication_handler = handler`.
#[expect(unsafe_code, reason = "stores a field of the live record")]
fn set_authentication_handler(
    this: *mut ServerNetworkAdminSocketHandler,
    handler: Option<Box<auth::Handler>>,
) {
    // SAFETY: The module's contract; the old handler's drop only wipes its keys.
    unsafe { (*this).authentication_handler = handler };
}

/// `ServerNetworkAdminSocketHandler::Iterate()`: every admin in ascending index order. The one
/// whose destructor runs is left out: the pool still lists its slot, but not its record any more.
pub(crate) fn iterate() -> impl Iterator<Item = *mut ServerNetworkAdminSocketHandler> {
    NETWORK_ADMIN_SOCKET_POOL
        .iter()
        .filter(|this| !this.is_null())
}

/// `IterateActive()`: an iterable ensemble of all active admin sockets.
pub(crate) fn iterate_active() -> impl Iterator<Item = *mut ServerNetworkAdminSocketHandler> {
    iterate().filter(|&this| status(this) == AdminStatus::ADMIN_STATUS_ACTIVE)
}

/// The active admins that registered for automatic updates of this type.
fn iterate_automatic(
    r#type: AdminUpdateType,
) -> impl Iterator<Item = *mut ServerNetworkAdminSocketHandler> {
    iterate_active()
        .filter(move |&this| update_frequency(this, r#type).test(AdminUpdateFrequency::Automatic))
}

/// `new ServerNetworkAdminSocketHandler(s)`: create a new socket for the server side of the admin
/// network. `s` is the socket to connect with.
fn create(s: Socket) -> *mut ServerNetworkAdminSocketHandler {
    NETWORK_ADMIN_SOCKET_POOL.allocate(|index| ServerNetworkAdminSocketHandler {
        address: NetworkAddress::new(b"", 0, AF_UNSPEC),
        connect_time: steady_clock_nanoseconds(),
        update_frequency: [AdminUpdateFrequencies::EMPTY; ADMIN_UPDATE_END],
        authentication_handler: None,
        status: AdminStatus::ADMIN_STATUS_INACTIVE,
        admin_version: Vec::new(),
        admin_name: Vec::new(),
        tcp: NetworkTCPSocketHandler::new(s),
        index,
    })
}

/// `delete this`: the record is freed memory afterwards.
#[expect(unsafe_code, reason = "deletes a pool item")]
pub(crate) fn delete(this: *mut ServerNetworkAdminSocketHandler) {
    // SAFETY: The module's contract: a live item of the pool, not read after.
    unsafe { NETWORK_ADMIN_SOCKET_POOL.delete(this) };
}

impl Drop for ServerNetworkAdminSocketHandler {
    /// Clear everything related to this admin.
    fn drop(&mut self) {
        debug!(net, 3, "[admin] {} has disconnected", NameAndVersion(self));
        if console::redirect_console_to_admin() == self.index {
            console::set_redirect_console_to_admin(AdminID::Invalid);
        }

        let console = &mut self.update_frequency
            [usize::from(AdminUpdateType::ADMIN_UPDATE_CONSOLE.to_underlying())];
        if console.test(AdminUpdateFrequency::Automatic) {
            *console = AdminUpdateFrequencies::EMPTY;
            debug_reconsider_send_remote_messages();
        }
    }
}

/// `TCPListenHandler<ServerNetworkAdminSocketHandler, ADMIN_PACKET_SERVER_FULL,
/// ADMIN_PACKET_SERVER_BANNED>`: the listener for the admins.
#[derive(Debug)]
pub(crate) struct AdminListener;

impl TCPListenHandler for AdminListener {
    type Client = *mut ServerNetworkAdminSocketHandler;
    const FULL_PACKET: PacketType = PacketAdminType::ADMIN_PACKET_SERVER_FULL.to_underlying();
    const BAN_PACKET: PacketType = PacketAdminType::ADMIN_PACKET_SERVER_BANNED.to_underlying();

    fn sockets() -> &'static GameState<SocketList> {
        static SOCKETS: GameState<SocketList> = GameState::new(SocketList::new());
        &SOCKETS
    }

    fn get_name() -> &'static str {
        "admin"
    }

    /// `AllowConnection`: whether a connection is allowed or not at this moment.
    fn allow_connection(&self) -> bool {
        settings_client().network.admin_authentication_configured()
            && NETWORK_ADMIN_SOCKET_POOL.can_allocate(1)
    }

    /// `AcceptConnection`: handle the acceptance of a connection. `s` is the socket of the new
    /// connection and `address` the address of the peer.
    #[expect(unsafe_code, reason = "stores a field of the new record")]
    fn accept_connection(&self, s: Socket, address: &NetworkAddress) {
        let this = create(s);
        // Save the IP of the client
        // SAFETY: The module's contract; the new record's address is empty.
        unsafe { (*this).address = address.clone() };
    }

    fn iterate(&self) -> impl Iterator<Item = Self::Client> {
        iterate()
    }

    fn tcp(client: Self::Client) -> *mut NetworkTCPSocketHandler {
        tcp(client)
    }
}

/// `ServerNetworkAdminSocketHandler::Receive`, the `Receive` of its listener: accept the admins
/// that wait, and receive the packets of all. `Err` is an exception of a console command, which the
/// frame holds.
pub(crate) fn receive(session: &Session, frame: *mut Frame) -> Result<(), Threw> {
    tcp_listen::receive(&AdminListener, |this| {
        tcp_admin::receive_packets(session, frame, this).map(drop)
    })
    .map(drop)
}

/// `SendPackets()`, with the virtual `CloseConnection` of an admin: `this` may be freed memory
/// afterwards.
pub(crate) fn send_packets(this: *mut ServerNetworkAdminSocketHandler) {
    if network_tcp::send_packets(tcp(this), false) == Err(CloseConnection) {
        close_connection(this);
    }
}

/// `ServerNetworkAdminSocketHandler::Send`: send the packets for the server sockets.
pub(crate) fn send() {
    for this in iterate() {
        if status(this) <= AdminStatus::ADMIN_STATUS_AUTHENTICATE
            && steady_clock_nanoseconds()
                > connect_time(this) + ADMIN_AUTHORISATION_TIMEOUT * NANOSECONDS_PER_SECOND
        {
            debug!(
                net,
                2,
                "[admin] Admin did not send its authorisation within {} seconds",
                ADMIN_AUTHORISATION_TIMEOUT
            );
            close_connection(this);
            continue;
        }
        if network_tcp::writable(tcp(this)) {
            send_packets(this);
        }
    }
}

/***********
 * Sending functions for admin network
 ************/

/// `std::make_unique<Packet>(this, type)`.
#[expect(unsafe_code, reason = "a packet of the live admin")]
fn packet_new(this: *mut ServerNetworkAdminSocketHandler, r#type: PacketAdminType) -> PacketState {
    // SAFETY: The module's contract: the live admin's handler, which outlives its packets.
    unsafe {
        packet::new_outgoing(
            network_tcp::handler(tcp(this)),
            r#type.to_underlying(),
            COMPAT_MTU,
        )
    }
}

/// `this->SendPacket(p)`.
fn packet_send(this: *mut ServerNetworkAdminSocketHandler, p: PacketState) {
    network_tcp::send_packet(tcp(this), p);
}

/// `SendError`: send an error to the admin, and close its connection. The packet is only queued.
///
/// The packet holds:
/// - `uint8_t`: the [`NetworkErrorCode`] the error caused.
fn send_error(
    this: *mut ServerNetworkAdminSocketHandler,
    error: NetworkErrorCode,
) -> NetworkRecvStatus {
    /* Whatever the error might be, authentication (keys) must be released as soon as possible. */
    set_authentication_handler(this, None);

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_ERROR);

    p.send_uint8(error.to_underlying());
    packet_send(this, p);

    let error_message = get_string(get_network_error_msg(error), []);

    debug!(
        net,
        1,
        "[admin] The admin {} made an error and has been disconnected: '{}'",
        NameAndVersion(this),
        Bytes(&error_message)
    );

    close_connection(this)
}

/// `SendProtocol`: send the protocol version to the admin.
///
/// Inform a just joined admin about the protocol specifics:
/// - `uint8_t`: protocol version.
/// - `bool`: further protocol data follows (repeats through all update packet types).
/// - `uint16_t`: update packet type.
/// - `uint16_t`: frequencies allowed for this update packet (bitwise).
fn send_protocol(this: *mut ServerNetworkAdminSocketHandler) -> NetworkRecvStatus {
    set_status(this, AdminStatus::ADMIN_STATUS_ACTIVE);

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_PROTOCOL);

    /* announce the protocol version */
    p.send_uint8(NETWORK_GAME_ADMIN_VERSION);

    for (i, frequencies) in (0..).zip(ADMIN_UPDATE_TYPE_FREQUENCIES) {
        p.send_bool(true);
        p.send_uint16(i);
        p.send_uint16(frequencies.base().into());
    }

    p.send_bool(false);
    packet_send(this, p);

    send_welcome(this)
}

/// `SendWelcome`: send a welcome message to the admin.
///
/// Welcome a connected admin to the game:
/// - string: name of the server.
/// - string: `OpenTTD` version string.
/// - `bool`: server is dedicated.
/// - string: name of the map.
/// - `uint32_t`: random seed of the map.
/// - `uint8_t`: landscape of the map.
/// - `uint32_t`: start date of the map.
/// - `uint16_t`: map width.
/// - `uint16_t`: map height.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original sends `Map::SizeX()` and `Map::SizeY()` as a `uint16_t`"
)]
fn send_welcome(this: *mut ServerNetworkAdminSocketHandler) -> NetworkRecvStatus {
    let shared = crate::command_post::shared();
    let game_creation = &settings_game().game_creation;
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_WELCOME);

    packet_send_string(
        &mut p,
        crate::owned_bytes::span(&settings_client().network.server_name),
    );
    p.send_string(crate::network_game_info::get_network_revision_string(
        shared,
    ));
    p.send_bool(network_dedicated());

    p.send_string(b""); // Used to be map-name.
    p.send_uint32(game_creation.generation_seed.get());
    p.send_uint8(game_creation.landscape.get().to_underlying());
    p.send_uint32(
        convert_ymd_to_date(game_creation.starting_year.get(), 0, 1)
            .base()
            .cast_unsigned(),
    );
    let map = World::new(shared);
    p.send_uint16(map.dimensions.size_x() as u16);
    p.send_uint16(map.size_y() as u16);

    packet_send(this, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `SendNewGame`: tell the admin we started a new game.
pub(crate) fn send_new_game(this: *mut ServerNetworkAdminSocketHandler) {
    let p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_NEWGAME);
    packet_send(this, p);
}

/// `SendShutdown`: tell the admin we're shutting down.
pub(crate) fn send_shutdown(this: *mut ServerNetworkAdminSocketHandler) {
    let p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_SHUTDOWN);
    packet_send(this, p);
}

/// `SendDate`: tell the admin the date.
///
/// - `uint32_t`: current game date.
fn send_date(this: *mut ServerNetworkAdminSocketHandler) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_DATE);

    p.send_uint32(calendar_date().base().cast_unsigned());
    packet_send(this, p);
}

/// `SendClientJoin`: tell the admin that a client joined.
///
/// - `uint32_t`: ID of the new client.
fn send_client_join(this: *mut ServerNetworkAdminSocketHandler, client_id: ClientID) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_JOIN);

    p.send_uint32(client_id.to_underlying());
    packet_send(this, p);
}

/// `SendClientInfo`: send an initial set of data from some client's information. `cs` is the socket
/// of the client and `ci` the information about the client.
///
/// Client information of a specific client:
/// - `uint32_t`: ID of the client.
/// - string: network address of the client.
/// - string: name of the client.
/// - `uint8_t`: language of the client.
/// - `uint32_t`: date the client joined the game.
/// - `uint8_t`: ID of the company the client is playing as (255 for spectators).
#[expect(unsafe_code, reason = "borrows the live socket's address")]
fn send_client_info(
    this: *mut ServerNetworkAdminSocketHandler,
    cs: Option<*mut GameSocket>,
    ci: Option<ClientInfoRef>,
) {
    /* Only send data when we're a proper client, not just someone trying to query the server. */
    let Some(ci) = ci else {
        return;
    };

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_INFO);

    p.send_uint32(ci.client_id().to_underlying());
    p.send_string(cs.map_or(b"", |cs| {
        // SAFETY: The live socket of a client, whose address does not change.
        unsafe { network_server::get_client_ip(cs) }
    }));
    packet_send_string(&mut p, ci.client_name());
    p.send_uint8(0); // Used to be language
    p.send_uint32(ci.join_date().base().cast_unsigned());
    p.send_uint8(ci.client_playas().base());

    packet_send(this, p);
}

/// `SendClientUpdate`: send an update for some client's information.
///
/// Client update details on a specific client (e.g. after rename or move):
/// - `uint32_t`: ID of the client.
/// - string: name of the client.
/// - `uint8_t`: ID of the company the client is playing as (255 for spectators).
fn send_client_update(this: *mut ServerNetworkAdminSocketHandler, ci: ClientInfoRef) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_UPDATE);

    p.send_uint32(ci.client_id().to_underlying());
    packet_send_string(&mut p, ci.client_name());
    p.send_uint8(ci.client_playas().base());

    packet_send(this, p);
}

/// `SendClientQuit`: tell the admin that a client quit.
///
/// - `uint32_t`: ID of the client that just left.
fn send_client_quit(this: *mut ServerNetworkAdminSocketHandler, client_id: ClientID) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_QUIT);

    p.send_uint32(client_id.to_underlying());
    packet_send(this, p);
}

/// `SendClientError`: tell the admin that a client made an error.
///
/// Notification about a client error (and thus the clients disconnection):
/// - `uint32_t`: ID of the client that made the error.
/// - `uint8_t`: error the client made (see [`NetworkErrorCode`]).
fn send_client_error(
    this: *mut ServerNetworkAdminSocketHandler,
    client_id: ClientID,
    error: NetworkErrorCode,
) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_ERROR);

    p.send_uint32(client_id.to_underlying());
    p.send_uint8(error.to_underlying());
    packet_send(this, p);
}

/// `SendCompanyNew`: tell the admin that a new company was founded.
///
/// - `uint8_t`: ID of the new company.
fn send_company_new(this: *mut ServerNetworkAdminSocketHandler, company_id: CompanyID) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_NEW);
    p.send_uint8(company_id.base());

    packet_send(this, p);
}

/// The start that [`send_company_info`] and [`send_company_update`] share.
fn send_company_identity(p: &mut PacketState, c: CompanyRef) {
    let index = c.index().base();
    p.send_uint8(index);
    p.send_string(&get_string(STR_COMPANY_NAME, [Integer(index.into())]));
    p.send_string(&get_string(STR_PRESIDENT_NAME, [Integer(index.into())]));
    p.send_uint8(c.colour().to_underlying());
    p.send_bool(true);
}

/// `CeilDiv(c->Finances().months_of_bankruptcy, 3)`, as a `uint8_t`.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "a field-sized load of the live company; a third of a `uint8_t` fits one"
)]
fn quarters_of_bankruptcy(c: CompanyRef) -> u8 {
    ceil_div(
        u32::from(read_field!(c.finances(), months_of_bankruptcy)),
        3,
    ) as u8
}

/// `SendCompanyInfo`: send the admin some information about a company.
///
/// Company information on a specific company:
/// - `uint8_t`: ID of the company.
/// - string: name of the company.
/// - string: name of the companies manager.
/// - `uint8_t`: main company colour.
/// - `bool`: company is protected.
/// - `uint32_t`: year the company was inaugurated.
/// - `bool`: company is an AI.
/// - `uint8_t`: quarters of bankruptcy.
fn send_company_info(this: *mut ServerNetworkAdminSocketHandler, c: CompanyRef) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_INFO);

    send_company_identity(&mut p, c);
    p.send_uint32(c.inaugurated_year().base().cast_unsigned());
    p.send_bool(c.is_ai());
    p.send_uint8(quarters_of_bankruptcy(c)); // send as quarters_of_bankruptcy

    packet_send(this, p);
}

/// `SendCompanyUpdate`: send an update about a company.
///
/// Company information of a specific company:
/// - `uint8_t`: ID of the company.
/// - string: name of the company.
/// - string: name of the companies manager.
/// - `uint8_t`: main company colour.
/// - `bool`: company is protected.
/// - `uint8_t`: quarters of bankruptcy.
fn send_company_update(this: *mut ServerNetworkAdminSocketHandler, c: CompanyRef) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_UPDATE);

    send_company_identity(&mut p, c);
    p.send_uint8(quarters_of_bankruptcy(c)); // send as quarters_of_bankruptcy

    packet_send(this, p);
}

/// `SendCompanyRemove`: tell the admin that a company got removed. `acrr` is the reason for
/// removal, e.g. bankruptcy or merger.
///
/// - `uint8_t`: ID of the company.
/// - `uint8_t`: reason for being removed (see [`AdminCompanyRemoveReason`]).
fn send_company_remove(
    this: *mut ServerNetworkAdminSocketHandler,
    company_id: CompanyID,
    acrr: AdminCompanyRemoveReason,
) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_REMOVE);

    p.send_uint8(company_id.base());
    p.send_uint8(acrr.to_underlying());

    packet_send(this, p);
}

/// `static_cast<uint16_t>(std::min<uint64_t>(UINT16_MAX, delivered_cargo.GetSum<OverflowSafeInt64>()))`.
fn delivered_cargo(
    amounts: &[u32; crate::cargo_type::CargoType::NUM_CARGO.base() as usize],
) -> u16 {
    let sum = crate::cargo_type::get_sum_i64(amounts).cast_unsigned();
    u16::try_from(sum).unwrap_or(u16::MAX)
}

/// `SendCompanyEconomy`: send economic information of all companies.
///
/// Economy update of a specific company:
/// - `uint8_t`: ID of the company.
/// - `uint64_t`: money.
/// - `uint64_t`: loan.
/// - `int64_t`: income.
/// - `uint16_t`: delivered cargo (this quarter).
/// - `uint64_t`: company value (last quarter).
/// - `uint16_t`: performance (last quarter).
/// - `uint16_t`: delivered cargo (last quarter).
/// - `uint64_t`: company value (previous quarter).
/// - `uint16_t`: performance (previous quarter).
/// - `uint16_t`: delivered cargo (previous quarter).
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "field-sized loads of the live company; `Send_uint16` narrows `performance_history`"
)]
fn send_company_economy(this: *mut ServerNetworkAdminSocketHandler) {
    for company in CompanyRef::iterate(crate::command_post::company()) {
        let finances = company.finances();
        /* Get the income. */
        let expenses = read_field!(finances, yearly_expenses[0]);
        let income = crate::company::neg(expenses.into_iter().fold(0, i64::saturating_add));

        let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_ECONOMY);

        p.send_uint8(company.index().base());

        /* Current information. */
        p.send_uint64(read_field!(finances, money).cast_unsigned());
        p.send_uint64(read_field!(finances, current_loan).cast_unsigned());
        p.send_uint64(income.cast_unsigned());
        p.send_uint16(delivered_cargo(&read_field!(
            finances,
            cur_economy.delivered_cargo
        )));

        /* Send stats for the last 2 quarters. */
        for i in 0..2 {
            p.send_uint64(read_field!(finances, old_economy[i].company_value).cast_unsigned());
            p.send_uint16(read_field!(finances, old_economy[i].performance_history) as u16);
            p.send_uint16(delivered_cargo(&read_field!(
                finances,
                old_economy[i].delivered_cargo
            )));
        }

        packet_send(this, p);
    }
}

/// `SendCompanyStats`: send statistics about the companies.
///
/// Company statistics on stations and vehicles:
/// - `uint8_t`: ID of the company.
/// - `uint16_t`: number of trains.
/// - `uint16_t`: number of lorries.
/// - `uint16_t`: number of busses.
/// - `uint16_t`: number of planes.
/// - `uint16_t`: number of ships.
/// - `uint16_t`: number of train stations.
/// - `uint16_t`: number of lorry stations.
/// - `uint16_t`: number of bus stops.
/// - `uint16_t`: number of airports and heliports.
/// - `uint16_t`: number of harbours.
fn send_company_stats(this: *mut ServerNetworkAdminSocketHandler) {
    /* Fetch the latest version of the stats. */
    let company_stats = network_get_company_stats();

    /* Go through all the companies. */
    for company in CompanyRef::iterate(crate::command_post::company()) {
        let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_STATS);

        /* Send the information. */
        p.send_uint8(company.index().base());

        let stats = &company_stats[usize::from(company.index().base())];
        for count in stats.num_vehicle {
            p.send_uint16(count);
        }

        for count in stats.num_station {
            p.send_uint16(count);
        }

        packet_send(this, p);
    }
}

/// `SendChat`: send a chat message.
/// - `action`: the action associated with the message.
/// - `desttype`: the destination type.
/// - `client_id`: the origin of the chat message.
/// - `msg`: the actual message.
/// - `data`: arbitrary extra data.
///
/// Send chat from the game into the admin network:
/// - `uint8_t`: action such as `NETWORK_ACTION_CHAT_CLIENT` (see [`NetworkAction`]).
/// - `uint8_t`: destination type such as `DESTTYPE_BROADCAST` (see [`DestType`]).
/// - `uint32_t`: ID of the client who sent this message.
/// - string: message.
/// - `uint64_t`: money (only when it is a 'give money' action).
fn send_chat(
    this: *mut ServerNetworkAdminSocketHandler,
    action: NetworkAction,
    desttype: DestType,
    client_id: ClientID,
    msg: &[u8],
    data: i64,
) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CHAT);

    p.send_uint8(action.to_underlying());
    p.send_uint8(desttype.to_underlying());
    p.send_uint32(client_id.to_underlying());
    p.send_string(msg);
    p.send_uint64(data.cast_unsigned());

    packet_send(this, p);
}

/// `SendRconEnd`: send a notification indicating the rcon command has completed. `command` is the
/// original command sent.
///
/// - string: the command as requested by the admin connection.
fn send_rcon_end(this: *mut ServerNetworkAdminSocketHandler, command: &[u8]) -> NetworkRecvStatus {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_RCON_END);

    p.send_string(command);
    packet_send(this, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `SendRcon`: send the reply of an rcon command. `colour` is the colour of the text and `result`
/// the result of the command.
///
/// Result of an rcon command:
/// - `uint16_t`: colour as it would be used on the server or a client.
/// - string: output of the executed command.
fn send_rcon(this: *mut ServerNetworkAdminSocketHandler, colour: TextColour, result: &[u8]) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_RCON);

    p.send_uint16(colour.to_underlying());
    p.send_string(result);
    packet_send(this, p);
}

/// Whether the admin has not been authorised, and may send none but the packets of a login.
fn is_not_authorised(this: *mut ServerNetworkAdminSocketHandler) -> bool {
    status(this) <= AdminStatus::ADMIN_STATUS_AUTHENTICATE
}

/// `Receive_ADMIN_RCON`: execute a command on the servers console.
///
/// - string: command to be executed.
///
/// `Err` is what the command throws, which the frame holds. The redirection then stays set and no
/// end is sent, as the original's unwinding leaves it.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_rcon(
    session: &Session,
    frame: *mut Frame,
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> Result<NetworkRecvStatus, Threw> {
    if is_not_authorised(this) {
        return Ok(send_error(
            this,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
        ));
    }

    // SAFETY: This function's contract.
    let command = unsafe { packet_recv_text(p, NETWORK_RCONCOMMAND_LENGTH) };

    debug!(
        net,
        3,
        "[admin] Rcon command from {}: {}",
        NameAndVersion(this),
        Bytes(&command)
    );

    let index = index(this);
    console::set_redirect_console_to_admin(index);
    iconsole_cmd_exec(&command, 0, (session.console_exception)(frame))?;
    console::set_redirect_console_to_admin(AdminID::Invalid);

    // The command may have deleted this admin, as `connect` does on a server that is not
    // dedicated. The original then sends the end from the deleted object
    // (`return this->SendRconEnd(command);`, network_admin.cpp:498), which is undefined; the port
    // stops here, by the ruling on #1199 (issuecomment-7596732786, 5).
    if NETWORK_ADMIN_SOCKET_POOL.get_if_valid(index) != Some(this) {
        return Ok(NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT);
    }
    Ok(send_rcon_end(this, &command))
}

/// `Receive_ADMIN_GAMESCRIPT`: send a JSON string to the current active `GameScript`.
///
/// - json: JSON string for the `GameScript`.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_gamescript(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let json = unsafe { packet_recv_text(p, NETWORK_GAMESCRIPT_JSON_LENGTH) };

    debug!(
        net,
        6,
        "[admin] GameScript JSON from {}: {}",
        NameAndVersion(this),
        Bytes(&json)
    );

    crate::game::new_text_event(&ScriptTextEvent::admin_port(&json));
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_ADMIN_PING`: ping the server, requiring the server to reply with a pong packet.
///
/// - `uint32_t`: integer value to pass to the server, which is quoted in the reply.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_ping(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let d1 = unsafe { packet::recv_uint32(p) };

    debug!(net, 6, "[admin] Ping from {}: {}", NameAndVersion(this), d1);

    send_pong(this, d1)
}

/// Whether [`send_console`] sends texts of these lengths.
const fn fits_console_packet(origin: usize, string: usize) -> bool {
    /* If the length of both strings, plus the 2 '\0' terminations and 3 bytes of the packet
     * are bigger than the MTU, just ignore the message. Better safe than sorry. It should
     * never occur though as the longest strings are chat messages, which are still 30%
     * smaller than COMPAT_MTU. */
    origin + string + 2 + 3 < COMPAT_MTU
}

/// `SendConsole`: send console output of other clients. `origin` is the origin of the string and
/// `string` the string that's put on the console.
///
/// Send what would be printed on the server's console also into the admin network:
/// - string: the origin of the text, e.g. "console" for console, or "net" for network related
///   (debug) messages.
/// - string: text as found on the console of the server.
fn send_console(this: *mut ServerNetworkAdminSocketHandler, origin: &[u8], string: &[u8]) {
    if !fits_console_packet(origin.len(), string.len()) {
        return;
    }

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CONSOLE);

    p.send_string(origin);
    p.send_string(string);
    packet_send(this, p);
}

/// `SendGameScript`: send `GameScript` JSON output.
///
/// - string: the JSON string.
fn send_game_script(this: *mut ServerNetworkAdminSocketHandler, json: &[u8]) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_GAMESCRIPT);

    p.send_string(json);
    packet_send(this, p);
}

/// `SendPong`: send ping-reply (pong) to the admin that sent us the ping packet.
///
/// - `uint32_t`: integer identifier - should be the same as read from the admins ping packet.
fn send_pong(this: *mut ServerNetworkAdminSocketHandler, d1: u32) -> NetworkRecvStatus {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_PONG);

    p.send_uint32(d1);
    packet_send(this, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `SendCmdNames`: send the names of the commands.
///
/// Send `DoCommand` names to the bot upon request only. Multiple of these packets can follow each
/// other in order to provide all known `DoCommand` names.
///
/// NOTICE: Data provided with this packet is not stable and will not be treated as such. Do not
/// rely on IDs or names to be constant across different versions / revisions of `OpenTTD`. Data
/// provided in this packet is for logging purposes only.
///
/// These three fields are repeated until the packet is full:
/// - `bool`: data to follow.
/// - `uint16_t`: ID of the `DoCommand`.
/// - string: name of `DoCommand`.
#[expect(unsafe_code, reason = "reads the static command table")]
fn send_cmd_names(this: *mut ServerNetworkAdminSocketHandler) {
    let commands = crate::command_post::command();
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CMD_NAMES);

    for i in 0..crate::command_type::Commands::CMD_END.to_underlying() {
        // SAFETY: `GetCommandName` views the static command table.
        let cmdname = unsafe { (commands.command_name)(i).bytes() };

        /* Should COMPAT_MTU be exceeded, start a new packet
         * (magic 5: 1 bool "more data" and one uint16_t "command id", one
         * byte for string '\0' termination and 1 bool "no more data" */
        if !p.can_write(cmdname.len() + 5) {
            p.send_bool(false);
            packet_send(this, p);

            p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CMD_NAMES);
        }

        p.send_bool(true);
        p.send_uint16(i.into());
        p.send_string(cmdname);
    }

    /* Marker to notify the end of the packet has been reached. */
    p.send_bool(false);
    packet_send(this, p);
}

/// `SendCmdLogging`: send a command for logging purposes. `client_id` is the client executing the
/// command and `cp` the command that would be executed.
///
/// NOTICE: Data provided with this packet is not stable and will not be treated as such. Do not
/// rely on IDs or names to be constant across different versions / revisions of `OpenTTD`. Data
/// provided in this packet is for logging purposes only.
///
/// - `uint32_t`: ID of the client sending the command.
/// - `uint8_t`: ID of the company (`0..MAX_COMPANIES-1`).
/// - `uint16_t`: ID of the command.
/// - variable: command specific buffer with encoded parameters of variable length. The content
///   differs per command and can change without notification.
/// - `uint32_t`: frame of execution.
fn send_cmd_logging(
    this: *mut ServerNetworkAdminSocketHandler,
    client_id: ClientID,
    cp: &CommandPacket,
) {
    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_CMD_LOGGING);

    p.send_uint32(client_id.to_underlying());
    p.send_uint8(cp.company.base());
    p.send_uint16(cp.cmd.to_underlying().into());
    p.send_buffer(cp.data.as_slice());
    p.send_uint32(cp.frame);

    packet_send(this, p);
}

/***********
 * Receiving functions
 ************/

/// `Receive_ADMIN_JOIN`: join the admin network using an unsecured password exchange.
///
/// - string: unsecured password the server is expecting for this network.
/// - string: name of the application being used to connect.
/// - string: version string of the application being used to connect.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled and a live setting"
)]
pub(crate) unsafe fn receive_admin_join(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(this) != AdminStatus::ADMIN_STATUS_INACTIVE {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let network = &settings_client().network;
    if !network.allow_insecure_admin_login.get() {
        /* You're not authorized to login using this method. */
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED);
    }

    // SAFETY: This function's contract.
    let password = unsafe { packet_recv_text(p, NETWORK_PASSWORD_LENGTH) };

    // SAFETY: The live setting, which nothing changes before the comparisons end.
    let admin_password = unsafe { crate::owned_bytes::span(&network.admin_password).bytes() };
    if admin_password.is_empty() || admin_password != password {
        /* Password is invalid */
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_WRONG_PASSWORD);
    }

    // SAFETY: This function's contract.
    set_admin_name(this, unsafe {
        packet_recv_text(p, NETWORK_CLIENT_NAME_LENGTH)
    });
    // SAFETY: As above.
    set_admin_version(this, unsafe {
        packet_recv_text(p, NETWORK_REVISION_LENGTH)
    });

    if lacks_name_or_version(this) {
        /* no name or version supplied */
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
    }

    debug!(net, 3, "[admin] {} has connected", NameAndVersion(this));

    send_protocol(this)
}

/// `Receive_ADMIN_QUIT`: notification to the server that this admin is quitting.
pub(crate) fn receive_admin_quit(this: *mut ServerNetworkAdminSocketHandler) -> NetworkRecvStatus {
    /* The admin is leaving nothing else to do */
    close_connection(this)
}

/// `Receive_ADMIN_UPDATE_FREQUENCY`: register updates to be sent at certain frequencies (as
/// announced in the PROTOCOL packet).
///
/// - `uint16_t`: update type (see [`AdminUpdateType`]). Note integer type - see "Certain Packet
///   Information" in `docs/admin_network.md`.
/// - `uint16_t`: update frequency (see [`AdminUpdateFrequency`]), setting
///   `AdminUpdateFrequency::Poll` is always ignored.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "reads the packet being handled; the original casts both `uint16_t` to 8 bits"
)]
pub(crate) unsafe fn receive_admin_update_frequency(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let (r#type, freq) = unsafe {
        (
            AdminUpdateType::from_underlying(packet::recv_uint16(p) as u8),
            AdminUpdateFrequencies::from_base(packet::recv_uint16(p) as u8),
        )
    };

    let index = usize::from(r#type.to_underlying());
    if r#type >= AdminUpdateType::ADMIN_UPDATE_END
        || !ADMIN_UPDATE_TYPE_FREQUENCIES[index].all(freq)
    {
        /* The server does not know of this UpdateType. */
        debug!(
            net,
            1,
            "[admin] Not supported update frequency {} ({}) from {}",
            r#type.to_underlying(),
            freq.base(),
            NameAndVersion(this)
        );
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
    }

    write_field!(this, update_frequency[index], freq);

    if r#type == AdminUpdateType::ADMIN_UPDATE_CONSOLE {
        debug_reconsider_send_remote_messages();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_ADMIN_POLL`: poll the server for certain updates, an invalid poll (e.g. not existent
/// id) gets silently dropped.
///
/// - `uint8_t`: [`AdminUpdateType`] the server should answer for, only if
///   `AdminUpdateFrequency::Poll` is advertised in the PROTOCOL packet. Note integer type - see
///   "Certain Packet Information" in `docs/admin_network.md`.
/// - `uint32_t`: ID relevant to the packet type, e.g.
///   - the client ID for `ADMIN_UPDATE_CLIENT_INFO`. Use `UINT32_MAX` to show all clients.
///   - the company ID for `ADMIN_UPDATE_COMPANY_INFO`. Use `UINT32_MAX` to show all companies.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_poll(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let (r#type, d1) = unsafe {
        (
            AdminUpdateType::from_underlying(packet::recv_uint8(p)),
            packet::recv_uint32(p),
        )
    };

    match r#type {
        AdminUpdateType::ADMIN_UPDATE_DATE => {
            /* The admin is requesting the current date. */
            send_date(this);
        }

        AdminUpdateType::ADMIN_UPDATE_CLIENT_INFO => {
            /* The admin is requesting client info. */
            let server = || ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER);
            let client_id = ClientID::from_underlying(d1);
            if d1 == u32::MAX {
                send_client_info(this, None, server());
                for cs in network_server::iterate() {
                    send_client_info(this, Some(cs), socket::info(cs));
                }
            } else if client_id == ClientID::CLIENT_ID_SERVER {
                send_client_info(this, None, server());
            } else if let Some(cs) = network_server::get_by_client_id(client_id) {
                send_client_info(this, Some(cs), socket::info(cs));
            }
        }

        AdminUpdateType::ADMIN_UPDATE_COMPANY_INFO => {
            /* The admin is asking for company info. */
            let s = crate::command_post::company();
            if d1 == u32::MAX {
                for company in CompanyRef::iterate(s) {
                    send_company_info(this, company);
                }
            } else {
                // An ID that does not fit is past the end of the pool.
                let company = u8::try_from(d1)
                    .ok()
                    .and_then(|index| CompanyRef::get_if_valid(s, CompanyID::from_base(index)));
                if let Some(company) = company {
                    send_company_info(this, company);
                }
            }
        }

        AdminUpdateType::ADMIN_UPDATE_COMPANY_ECONOMY => {
            /* The admin is requesting economy info. */
            send_company_economy(this);
        }

        AdminUpdateType::ADMIN_UPDATE_COMPANY_STATS => {
            /* the admin is requesting company stats. */
            send_company_stats(this);
        }

        AdminUpdateType::ADMIN_UPDATE_CMD_NAMES => {
            /* The admin is requesting the names of DoCommands. */
            send_cmd_names(this);
        }

        _ => {
            /* An unsupported "poll" update type. */
            debug!(
                net,
                1,
                "[admin] Not supported poll {} ({}) from {}.",
                r#type.to_underlying(),
                d1,
                NameAndVersion(this)
            );
            return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
        }
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_ADMIN_CHAT`: send chat as the server.
///
/// - `uint8_t`: action such as `NETWORK_ACTION_CHAT_CLIENT` (see [`NetworkAction`]).
/// - `uint8_t`: destination type such as `DESTTYPE_BROADCAST` (see [`DestType`]).
/// - `uint32_t`: ID of the destination such as company or client id.
/// - string: message.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_chat(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let (action, desttype, dest, msg) = unsafe {
        (
            NetworkAction::from_underlying(packet::recv_uint8(p)),
            DestType::from_underlying(packet::recv_uint8(p)),
            packet::recv_uint32(p).cast_signed(),
            packet_recv_text(p, NETWORK_CHAT_LENGTH),
        )
    };

    match action {
        NetworkAction::NETWORK_ACTION_CHAT
        | NetworkAction::NETWORK_ACTION_CHAT_CLIENT
        | NetworkAction::NETWORK_ACTION_CHAT_COMPANY
        | NetworkAction::NETWORK_ACTION_SERVER_MESSAGE => {
            network_server::network_server_send_chat(
                action,
                desttype,
                dest,
                &msg,
                crate::network_client::own_client_id(),
                0,
                true,
            );
        }

        _ => {
            debug!(
                net,
                1,
                "[admin] Invalid chat action {} from admin {}.",
                action.to_underlying(),
                NameAndVersion(this)
            );
            return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
        }
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_ADMIN_EXTERNAL_CHAT`: send chat from the external source.
///
/// - string: name of the source this message came from.
/// - `uint16_t`: [`TextColour`] to use for the message.
/// - string: name of the user who sent the message.
/// - string: message.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_admin_external_chat(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if is_not_authorised(this) {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let (source, colour, user, msg) = unsafe {
        (
            packet_recv_text(p, NETWORK_CHAT_LENGTH),
            TextColour::from_underlying(packet::recv_uint16(p)),
            packet_recv_text(p, NETWORK_CHAT_LENGTH),
            packet_recv_text(p, NETWORK_CHAT_LENGTH),
        )
    };

    if !is_valid_console_colour(colour) {
        debug!(
            net,
            1,
            "[admin] Not supported chat colour {} ({}, {}, {}) from {}.",
            colour.to_underlying(),
            Bytes(&source),
            Bytes(&user),
            Bytes(&msg),
            NameAndVersion(this)
        );
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
    }

    network_server::network_server_send_external_chat(&source, colour, &user, &msg);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/*
 * Secure authentication send and receive methods.
 */

/// `Receive_ADMIN_JOIN_SECURE`: join the admin network using a secure authentication method.
///
/// - string: name of the application being used to connect.
/// - string: version string of the application being used to connect.
/// - `uint16_t`: bitmask of supported authentication methods. See [`NetworkAuthenticationMethod`]
///   for the supported methods.
///
/// The server will determine which of the authentication methods supplied by the client will be
/// used. When there is no supported authentication method, an `ADMIN_PACKET_SERVER_ERROR` packet
/// will be sent with `NETWORK_ERROR_NO_AUTHENTICATION_METHOD_AVAILABLE` as error.
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled, and hands the settings to the handler"
)]
pub(crate) unsafe fn receive_admin_join_secure(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(this) != AdminStatus::ADMIN_STATUS_INACTIVE {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    set_admin_name(this, unsafe {
        packet_recv_text(p, NETWORK_CLIENT_NAME_LENGTH)
    });
    // SAFETY: As above.
    set_admin_version(this, unsafe {
        packet_recv_text(p, NETWORK_REVISION_LENGTH)
    });
    // SAFETY: As above.
    let method_mask = NetworkAuthenticationMethodMask::from_base(unsafe { packet::recv_uint16(p) });

    /* Always exclude key exchange only, as that provides no credential checking. */
    let method_mask = method_mask.reset(NetworkAuthenticationMethod::X25519_KeyExchangeOnly);

    if lacks_name_or_version(this) {
        /* No name or version supplied. */
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET);
    }

    let network = &settings_client().network;
    // SAFETY: The settings live for the process.
    let handler = unsafe {
        auth::server_new(
            random_bytes_with_fallback,
            network.admin_password.as_ptr(),
            network.admin_authorized_keys.as_ptr(),
            method_mask,
        )
    };
    // SAFETY: The new handler and its settings.
    if !unsafe { auth::can_be_used(&raw const *handler) } {
        return send_error(
            this,
            NetworkErrorCode::NETWORK_ERROR_NO_AUTHENTICATION_METHOD_AVAILABLE,
        );
    }

    set_authentication_handler(this, Some(handler));
    debug!(net, 3, "[admin] {} has connected", NameAndVersion(this));

    send_auth_request(this)
}

/// `SendAuthRequest`: server requests authentication challenge from the admin.
///
/// - `uint8_t`: the chosen authentication method from [`NetworkAuthenticationMethod`].
///
/// With `X25519_PAKE` and `X25519_AuthorizedKey`:
/// - `32 * uint8_t`: public key of the server.
/// - `24 * uint8_t`: nonce to use for the encryption.
#[expect(unsafe_code, reason = "writes the packet with the live handler")]
fn send_auth_request(this: *mut ServerNetworkAdminSocketHandler) -> NetworkRecvStatus {
    set_status(this, AdminStatus::ADMIN_STATUS_AUTHENTICATE);

    let owner = authentication_handler(this);
    debug!(
        net,
        6,
        "[admin] {} authenticating using {}",
        NameAndVersion(this),
        // SAFETY: The module's contract: the admin's live handler.
        unsafe { &*owner }.name()
    );

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_AUTH_REQUEST);
    // SAFETY: As above, and the packet.
    unsafe { auth::send_request(owner, &raw mut p) };

    packet_send(this, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `SendEnableEncryption`: indication to the client that authentication is complete and encryption
/// has to be used from here on forward. The encryption uses the shared keys generated by the last
/// `AUTH_REQUEST` key exchange.
///
/// - `24 * uint8_t`: nonce for encrypted connection.
///
/// `owner` is the admin's live handler.
#[expect(unsafe_code, reason = "writes the packet with the live handler")]
fn send_enable_encryption(
    this: *mut ServerNetworkAdminSocketHandler,
    owner: *mut auth::Handler,
) -> NetworkRecvStatus {
    if status(this) != AdminStatus::ADMIN_STATUS_AUTHENTICATE {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let mut p = packet_new(this, PacketAdminType::ADMIN_PACKET_SERVER_ENABLE_ENCRYPTION);
    // SAFETY: The module's contract: the admin's live handler, and the packet.
    unsafe { auth::send_enable(owner, &raw mut p) };
    packet_send(this, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_ADMIN_AUTH_RESPONSE`: admin responds to `ADMIN_PACKET_SERVER_AUTH_REQUEST` with the
/// appropriate data given the agreed upon [`NetworkAuthenticationMethod`].
///
/// With `X25519_PAKE` and `X25519_AuthorizedKey`:
/// - `32 * uint8_t`: public key of the client.
/// - `16 * uint8_t`: message authentication code (mac).
/// - `8 * uint8_t`: encrypted message of the authentication (just random bytes).
///
/// # Safety
/// `this` is a live admin and `p` the packet being handled.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled with the live handler"
)]
pub(crate) unsafe fn receive_admin_auth_response(
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(this) != AdminStatus::ADMIN_STATUS_AUTHENTICATE {
        return send_error(this, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let owner = authentication_handler(this);
    // SAFETY: This function's contract, and the module's: an admin that authenticates has its
    // handler.
    match unsafe { auth::receive_response(owner, p) } {
        ResponseResult::Authenticated => {
            debug!(net, 3, "[admin] {} authenticated", NameAndVersion(this));

            // The status has been tested, so this only queues its packet, which goes out as it is:
            // the streams below encrypt from the next one on.
            send_enable_encryption(this, owner);

            let receive = auth::create_client_to_server_encryption_handler(owner);
            let send = auth::create_server_to_client_encryption_handler(owner);
            network_core::enable_encryption(network_tcp::handler(tcp(this)), receive, send);
            set_authentication_handler(this, None);
            send_protocol(this)
        }

        ResponseResult::RetryNextMethod => {
            debug!(
                net,
                6,
                "[admin] {} authentication failed, trying next method",
                NameAndVersion(this)
            );
            send_auth_request(this)
        }

        _ => {
            debug!(
                net,
                3,
                "[admin] {} authentication failed",
                NameAndVersion(this)
            );
            send_error(this, NetworkErrorCode::NETWORK_ERROR_WRONG_PASSWORD)
        }
    }
}

/*
 * Useful wrapper functions
 */

/// `NetworkAdminClientInfo`: notify the admin network of a new client (if they did opt in for the
/// respective update). `cs` is the client info; if `new_client`, this is a new client, and the
/// respective packet is sent too.
pub(crate) fn network_admin_client_info(cs: *mut GameSocket, new_client: bool) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CLIENT_INFO) {
        send_client_info(this, Some(cs), socket::info(cs));
        if new_client {
            send_client_join(this, socket::client_id(cs));
        }
    }
}

/// `NetworkAdminClientUpdate`: notify the admin network of a client update (if they did opt in for
/// the respective update).
pub(crate) fn network_admin_client_update(ci: ClientInfoRef) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CLIENT_INFO) {
        send_client_update(this, ci);
    }
}

/// `NetworkAdminClientQuit`: notify the admin network that a client quit (if they have opt in for
/// the respective update).
pub(crate) fn network_admin_client_quit(client_id: ClientID) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CLIENT_INFO) {
        send_client_quit(this, client_id);
    }
}

/// `NetworkAdminClientError`: notify the admin network of a client error (if they have opt in for
/// the respective update). `client_id` is the client that made the error and `error_code` the error
/// that was caused.
pub(crate) fn network_admin_client_error(client_id: ClientID, error_code: NetworkErrorCode) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CLIENT_INFO) {
        send_client_error(this, client_id, error_code);
    }
}

/// The active admins that registered for automatic updates of the companies, and for nothing else
/// of them: an admin that also registered to poll them is left out.
fn iterate_company_info() -> impl Iterator<Item = *mut ServerNetworkAdminSocketHandler> {
    iterate_active().filter(|&this| {
        update_frequency(this, AdminUpdateType::ADMIN_UPDATE_COMPANY_INFO)
            == AdminUpdateFrequencies::from_element(AdminUpdateFrequency::Automatic)
    })
}

/// `NetworkAdminCompanyNew`: notify the admin network of a new company. `company` is the company of
/// which details will be sent into the admin network.
pub(crate) fn network_admin_company_new(company: Option<CompanyRef>) {
    let Some(company) = company else {
        debug!(net, 1, "[admin] Empty company given for update");
        return;
    };

    for this in iterate_company_info() {
        send_company_new(this, company.index());
        send_company_info(this, company);
    }
}

/// `NetworkAdminCompanyUpdate`: notify the admin network of company updates. `company` is the
/// company of which updates are going to be sent into the admin network.
pub(crate) fn network_admin_company_update(company: Option<CompanyRef>) {
    let Some(company) = company else {
        return;
    };

    for this in iterate_company_info() {
        send_company_update(this, company);
    }
}

/// `NetworkAdminCompanyRemove`: notify the admin network of a company to be removed (including the
/// reason why). `bcrr` is the reason why the company got removed (e.g. bankruptcy).
pub(crate) fn network_admin_company_remove(company_id: CompanyID, bcrr: AdminCompanyRemoveReason) {
    for this in iterate_active() {
        send_company_remove(this, company_id, bcrr);
    }
}

/// `NetworkAdminChat`: send chat to the admin network (if they did opt in for the respective
/// update).
pub(crate) fn network_admin_chat(
    action: NetworkAction,
    desttype: DestType,
    client_id: ClientID,
    msg: &[u8],
    data: i64,
    from_admin: bool,
) {
    if from_admin {
        return;
    }

    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CHAT) {
        send_chat(this, action, desttype, client_id, msg, data);
    }
}

/// `NetworkServerSendAdminRcon`: pass the rcon reply to the admin.
/// - `admin_index`: the admin to give the reply.
/// - `colour_code`: the colour of the string.
/// - `string`: the string to show.
pub(crate) fn network_server_send_admin_rcon(
    admin_index: AdminID,
    colour_code: TextColour,
    string: &[u8],
) {
    let this = NETWORK_ADMIN_SOCKET_POOL.get(admin_index);
    send_rcon(this, colour_code, string);
}

/// `NetworkAdminConsole`: send console to the admin network (if they did opt in for the respective
/// update). `origin` is the origin of the message and `string` the message as printed on the
/// console.
pub(crate) fn network_admin_console(origin: &[u8], string: &[u8]) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CONSOLE) {
        send_console(this, origin, string);
    }
}

/// `NetworkAdminGameScript`: send `GameScript` JSON to the admin network (if they did opt in for the
/// respective update). `json` is the JSON data as received from the `GameScript`.
fn network_admin_game_script(json: &[u8]) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_GAMESCRIPT) {
        send_game_script(this, json);
    }
}

/// `NetworkAdminGameScript` for C++.
///
/// # Safety
/// `json` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_admin_game_script(json: ByteSpan) {
    // SAFETY: The caller's contract.
    network_admin_game_script(unsafe { json.bytes() });
}

/// `NetworkAdminCmdLogging`: distribute `CommandPacket` details over the admin network for logging
/// purposes. `client_id` is the owner of the `CommandPacket` (who sent us the `CommandPacket`) and
/// `cp` the `CommandPacket` to be distributed.
pub(crate) fn network_admin_cmd_logging(client_id: ClientID, cp: &CommandPacket) {
    for this in iterate_automatic(AdminUpdateType::ADMIN_UPDATE_CMD_LOGGING) {
        send_cmd_logging(this, client_id, cp);
    }
}

/// `WelcomeAll`: send a Welcome packet to all connected admins.
pub(crate) fn welcome_all() {
    for this in iterate_active() {
        send_welcome(this);
    }
}

/// `NetworkAdminUpdate`: send (push) updates to the admin network as they have registered for these
/// updates. `freq` is the frequency to be processed.
pub(crate) fn network_admin_update(freq: AdminUpdateFrequency) {
    for this in iterate_active() {
        for i in 0..AdminUpdateType::ADMIN_UPDATE_END.to_underlying() {
            let r#type = AdminUpdateType::from_underlying(i);
            if update_frequency(this, r#type).test(freq) {
                /* Update the admin for the required details */
                match r#type {
                    AdminUpdateType::ADMIN_UPDATE_DATE => send_date(this),

                    AdminUpdateType::ADMIN_UPDATE_COMPANY_ECONOMY => send_company_economy(this),

                    AdminUpdateType::ADMIN_UPDATE_COMPANY_STATS => send_company_stats(this),

                    _ => crate::services_assert::not_reached(),
                }
            }
        }
    }
}

/// Admins of the pool for the tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::{
        AdminStatus, AdminUpdateFrequencies, AdminUpdateType, ServerNetworkAdminSocketHandler,
    };
    use crate::os_abstraction::Socket;
    use crate::services_assert::native_assert;

    /// An active admin without a connection, which has registered for these updates.
    #[expect(unsafe_code, reason = "field-sized stores to the new record")]
    pub(crate) fn admin(
        updates: &[(AdminUpdateType, AdminUpdateFrequencies)],
    ) -> *mut ServerNetworkAdminSocketHandler {
        native_assert!(super::NETWORK_ADMIN_SOCKET_POOL.can_allocate(1));
        let this = super::create(Socket::INVALID_SOCKET);
        super::set_status(this, AdminStatus::ADMIN_STATUS_ACTIVE);
        for &(r#type, frequencies) in updates {
            let index = usize::from(r#type.to_underlying());
            crate::raw_field::write_field!(this, update_frequency[index], frequencies);
        }
        this
    }
}

#[cfg(test)]
mod tests {
    use super::fits_console_packet;
    use crate::network_config::COMPAT_MTU;

    /// A line of the console is sent while both texts, their two ends and the packet's size and
    /// type stay below the limit of a packet.
    #[test]
    fn a_console_line_fits_below_the_packet_limit() {
        assert!(fits_console_packet(7, COMPAT_MTU - 6 - 7));
        assert!(!fits_console_packet(7, COMPAT_MTU - 5 - 7));
        assert!(fits_console_packet(COMPAT_MTU - 6, 0));
        assert!(!fits_console_packet(COMPAT_MTU - 5, 0));
    }
}
