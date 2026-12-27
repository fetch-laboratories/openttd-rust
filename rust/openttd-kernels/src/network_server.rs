/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The server's clients (`network_server.cpp`, `network_server.h`): `ClientStatus`, what the
//! server sends and receives of client info, names, moves, chat, the remote console and its
//! configuration, the writer of the map for a client, the statistics and cleaning of companies,
//! and the server's timers.
//!
//! Contract: every function runs with the game-state mutex held. A server socket lives until the
//! deferred deletions of `network_socket.rs`, so a walk over the sockets may close one. Sending a
//! packet only queues it. No reference to a client's record is held across a call that can change
//! the client list; a borrowed name ends before its client is renamed. The filter end of
//! [`PacketWriter`] alone runs without the game-state mutex, on the thread that saves.

use crate::address::{NetworkAddress, SocketList};
use crate::command::PostedCommand;
use crate::company::{CmdCompanyAllowListCtrl, CmdCompanyCtrl, CompanyRef};
use crate::company_base;
use crate::company_func::get_draw_string_company_colour;
use crate::company_identity::CmdRenamePresident;
use crate::company_type::{
    CompanyAllowListCtrlAction, CompanyCtrlAction, CompanyID, CompanyMask, CompanyRemoveReason,
    MAX_COMPANIES,
};
use crate::console;
use crate::console_func::{iconsole_cmd_exec, iconsole_print};
use crate::console_type::{CC_DEFAULT, CC_INFO, CC_WARNING};
use crate::debug::{Bytes, SignedHex, debug, format};
use crate::fileio_type::AbstractFileType;
use crate::game_state::GameState;
use crate::gfx_type::TextColour;
use crate::network_base::ClientInfoRef;
use crate::network_command::{CommandCallback, next_client};
use crate::network_config::{
    COMPAT_MTU, NETWORK_CHAT_LENGTH, NETWORK_CLIENT_NAME_LENGTH, NETWORK_PASSWORD_LENGTH,
    NETWORK_RCONCOMMAND_LENGTH, TCP_MTU,
};
use crate::network_connection::{EMPTY_TEXT, get_client_ip, send_error};
use crate::network_frame::{
    Services as FrameServices, packet_new, packet_recv_text, packet_send, packet_send_string,
};
use crate::network_internal::{MessageName, network_text_message};
use crate::network_socket::{self as socket, GameSocket};
use crate::network_tcp::NetworkTCPSocketHandler;
use crate::network_type::{
    ClientID, DestType, MAX_CLIENTS, NetworkAction, NetworkErrorCode, NetworkRecvStatus,
    NetworkVehicleType, authorized_keys_contain,
};
use crate::openttd::SwitchMode;
use crate::os_abstraction::Socket;
use crate::packet::{self, PacketType, State as PacketState};
use crate::saveload::control::wait_till_saved;
use crate::saveload::saveload_filter::{SaveFilter, SaveLoadError};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::station_type::StationFacility;
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData::{Integer, String as Text};
use crate::table::strings::{
    STR_COMPANY_NAME, STR_NETWORK_ERROR_LOSTCONNECTION, STR_NETWORK_SPECTATORS, STR_NULL,
};
use crate::tcp_admin::AdminUpdateFrequency;
use crate::tcp_game::PacketGameType;
use crate::tcp_listen::TCPListenHandler;
use crate::timer_game_common::{
    ConsoleException, IntervalTimer, Priority, TPeriod, Trigger, calendar_year, economy_date,
    economy_date_fract,
};
use crate::timer_game_realtime;
use crate::vehicle_type::VehicleType;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Status of a client, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientStatus(u8);
crate::enum_type::impl_underlying!(ClientStatus, u8; #[cfg(test)] to_underlying);

impl ClientStatus {
    /// The client is not connected nor active.
    pub const STATUS_INACTIVE: Self = Self(0);
    /// The client is authorizing with game (server) password.
    pub const STATUS_AUTH_GAME: Self = Self(1);
    /// The client is identifying itself.
    pub const STATUS_IDENTIFY: Self = Self(2);
    /// The client is checking `NewGRFs`.
    pub const STATUS_NEWGRFS_CHECK: Self = Self(3);
    /// The client is authorized.
    pub const STATUS_AUTHORIZED: Self = Self(4);
    /// The client is waiting as someone else is downloading the map.
    pub const STATUS_MAP_WAIT: Self = Self(5);
    /// The client is downloading the map.
    pub const STATUS_MAP: Self = Self(6);
    /// The client has downloaded the map.
    pub const STATUS_DONE_MAP: Self = Self(7);
    /// The client is catching up the delayed frames.
    pub const STATUS_PRE_ACTIVE: Self = Self(8);
    /// The client is active within in the game.
    pub const STATUS_ACTIVE: Self = Self(9);
    /// Must ALWAYS be on the end of this list!! (period).
    pub const STATUS_END: Self = Self(10);
}

/// `ServerNetworkGameSocketHandler::status` of a live server-side socket.
pub(crate) fn status(cs: *mut GameSocket) -> ClientStatus {
    ClientStatus(socket::status(cs))
}

/// Stores `ServerNetworkGameSocketHandler::status` of a live server-side socket.
pub(crate) fn set_status(cs: *mut GameSocket, status: ClientStatus) {
    socket::set_status(cs, status.0);
}

/// `ServerNetworkGameSocketHandler::GetName`.
pub(crate) const fn get_name() -> &'static str {
    "server"
}

/// `ServerNetworkGameSocketHandler::GetByClientID`: return the client socket given its
/// client-identifier, or `None` when not found.
pub(crate) fn get_by_client_id(f: &FrameServices, client_id: ClientID) -> Option<*mut GameSocket> {
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if socket_client_id(f, client.socket) == client_id {
            return Some(client.socket);
        }
    }

    None
}

/// `cs->client_id`.
fn socket_client_id(f: &FrameServices, cs: *mut GameSocket) -> ClientID {
    ClientID::from_underlying((f.dispatch.client_id)(cs))
}

/// `Company::IsValidID(company)`.
fn is_valid_company(f: &FrameServices, company: CompanyID) -> bool {
    company_base::is_valid_id(f.command.company.shared, company)
}

/// `NetworkClientInfo::GetByClientID(client_id)->client_playas`'s colour in text:
/// `GetDrawStringCompanyColour(ci->client_playas)`.
fn client_colour(f: &FrameServices, ci: ClientInfoRef) -> TextColour {
    get_draw_string_company_colour(f.command.company.shared, ci.client_playas())
}

/// `InvalidateWindowData(WC_CLIENT_LIST, 0)`.
pub(crate) fn invalidate_client_list() {
    invalidate_window_data(
        WindowClass::WC_CLIENT_LIST,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/***********
 * Sending functions
 ************/

/// `ServerNetworkGameSocketHandler::SendClientInfo`: send the client information about a client.
/// `ci` is the client to send information about.
pub(crate) fn send_client_info(
    f: &FrameServices,
    cs: *mut GameSocket,
    ci: ClientInfoRef,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendClientInfo(): client_id={}",
        socket_client_id(f, cs).to_underlying(),
        ci.client_id().to_underlying()
    );

    if ci.client_id() != ClientID::INVALID_CLIENT_ID {
        let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_CLIENT_INFO);
        p.send_uint32(ci.client_id().to_underlying());
        p.send_uint8(ci.client_playas().base());
        packet_send_string(&mut p, ci.client_name());
        packet_send_string(&mut p, ci.public_key());

        packet_send(cs, p);
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendChat`: send a chat message.
/// - `action`: the action associated with the message.
/// - `client_id`: the origin of the chat message.
/// - `self_send`: whether we did send the message.
/// - `msg`: the actual message.
/// - `data`: arbitrary extra data.
pub(crate) fn send_chat(
    f: &FrameServices,
    cs: *mut GameSocket,
    action: NetworkAction,
    client_id: ClientID,
    self_send: bool,
    msg: &[u8],
    data: i64,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendChat(): action={}, client_id={}, self_send={}",
        socket_client_id(f, cs).to_underlying(),
        action.to_underlying(),
        client_id.to_underlying(),
        self_send
    );

    if status(cs) < ClientStatus::STATUS_PRE_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_CHAT);

    p.send_uint8(action.to_underlying());
    p.send_uint32(client_id.to_underlying());
    p.send_bool(self_send);
    p.send_string(msg);
    p.send_uint64(data.cast_unsigned());

    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendExternalChat`: send a chat message from external source.
/// - `source`: name of the source this message came from.
/// - `colour`: `TextColour` to use for the message.
/// - `user`: name of the user who sent the message.
/// - `msg`: the actual message.
fn send_external_chat(
    f: &FrameServices,
    cs: *mut GameSocket,
    source: &[u8],
    colour: TextColour,
    user: &[u8],
    msg: &[u8],
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendExternalChat(): source={}",
        socket_client_id(f, cs).to_underlying(),
        Bytes(source)
    );

    if status(cs) < ClientStatus::STATUS_PRE_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_EXTERNAL_CHAT);

    p.send_string(source);
    p.send_uint16(colour.to_underlying());
    p.send_string(user);
    p.send_string(msg);

    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendRConResult`: send the result of a console action.
/// `colour` is the colour of the result and `command` the command that was executed.
fn send_rcon_result(
    f: &FrameServices,
    cs: *mut GameSocket,
    colour: TextColour,
    command: &[u8],
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendRConResult()",
        socket_client_id(f, cs).to_underlying()
    );

    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_RCON);

    p.send_uint16(colour.to_underlying());
    p.send_string(command);
    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendMove`: tell that a client moved to another company.
/// `client_id` is the client that moved and `company_id` the company the client moved to.
fn send_move(
    f: &FrameServices,
    cs: *mut GameSocket,
    client_id: ClientID,
    company_id: CompanyID,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendMove(): client_id={}",
        socket_client_id(f, cs).to_underlying(),
        client_id.to_underlying()
    );

    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_MOVE);

    p.send_uint32(client_id.to_underlying());
    p.send_uint8(company_id.base());
    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendConfigUpdate`: send an update about the max
/// company/spectator counts.
pub(crate) fn send_config_update(f: &FrameServices, cs: *mut GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendConfigUpdate()",
        socket_client_id(f, cs).to_underlying()
    );

    let network = &settings_client().network;
    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_CONFIG_UPDATE);

    p.send_uint8(network.max_companies.get());
    packet_send_string(&mut p, crate::owned_bytes::span(&network.server_name));
    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// One chat message of `NetworkServerSendChat`.
struct Chat<'a> {
    f: &'a FrameServices,
    action: NetworkAction,
    desttype: DestType,
    msg: &'a [u8],
    from_id: ClientID,
    data: i64,
    from_admin: bool,
}

impl Chat<'_> {
    /// `cs->SendChat(action, client_id, self_send, msg, data)`.
    fn send(&self, cs: *mut GameSocket, client_id: ClientID, self_send: bool) {
        send_chat(
            self.f,
            cs,
            self.action,
            client_id,
            self_send,
            self.msg,
            self.data,
        );
    }

    /// `SendChat` to the sockets with this ID that are authorized: to the first alone where
    /// `once` is set.
    fn send_to(&self, receiver: ClientID, client_id: ClientID, self_send: bool, once: bool) {
        let mut cursor = 0;
        while let Some(client) = next_client(self.f.command, &mut cursor) {
            if socket_client_id(self.f, client.socket) == receiver
                && status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
            {
                self.send(client.socket, client_id, self_send);
                if once {
                    break;
                }
            }
        }
    }

    /// `NetworkTextMessage` in the colour of `ci`'s company.
    fn show(&self, ci: ClientInfoRef, self_send: bool, name: MessageName<'_>) {
        network_text_message(
            self.action,
            client_colour(self.f, ci),
            self_send,
            name,
            self.msg,
            Integer(self.data.cast_unsigned()),
        );
    }

    /// `NetworkAdminChat(action, desttype, from_id, msg, data, from_admin)`.
    fn show_admins(&self) {
        (self.f.connection.admin_chat)(
            self.action.to_underlying(),
            self.desttype.to_underlying(),
            self.from_id.to_underlying(),
            ByteSpan::of(self.msg),
            self.data,
            self.from_admin,
        );
    }

    /// The case `DESTTYPE_CLIENT`.
    fn to_client(&self, dest: ClientID) {
        /* Are we sending to the server? */
        if dest == ClientID::CLIENT_ID_SERVER {
            /* Display the text locally, and that is it */
            if let Some(ci) = ClientInfoRef::get_by_client_id(self.from_id) {
                self.show(ci, false, MessageName::Client(ci));

                if settings_client().network.server_admin_chat.get() {
                    self.show_admins();
                }
            }
        } else {
            /* Else find the client to send the message to */
            self.send_to(dest, self.from_id, false, true);
        }

        /* Display the message locally (so you know you have sent it) */
        if self.from_id != dest {
            if self.from_id == ClientID::CLIENT_ID_SERVER {
                if let Some(ci) = ClientInfoRef::get_by_client_id(self.from_id)
                    && let Some(ci_to) = ClientInfoRef::get_by_client_id(dest)
                {
                    self.show(ci, true, MessageName::Client(ci_to));
                }
            } else {
                self.send_to(self.from_id, dest, true, true);
            }
        }
    }

    /// The case `DESTTYPE_TEAM`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`(CompanyID)dest` keeps the low byte, and `ci_own->client_playas == dest` compares it as a `size_t`"
    )]
    fn to_team(&self, dest: i32) {
        let f = self.f;
        let company = CompanyID::from_base(dest as u8);
        /* If this is false, the message is already displayed on the client who sent it. */
        let mut show_local = true;
        /* Find all clients that belong to this company */
        let mut ci_to = None;
        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            let cs = client.socket;
            if let Some(ci) = socket::info(cs)
                && ci.client_playas() == company
                && status(cs) >= ClientStatus::STATUS_AUTHORIZED
            {
                self.send(cs, self.from_id, false);
                if socket_client_id(f, cs) == self.from_id {
                    show_local = false;
                }
                ci_to = Some(ci); // Remember a client that is in the company for company-name
            }
        }

        /* if the server can read it, let the admin network read it, too. */
        if CompanyID::from_base((f.command.company.shared.local_company)()) == company
            && settings_client().network.server_admin_chat.get()
        {
            self.show_admins();
        }

        let ci = ClientInfoRef::get_by_client_id(self.from_id);
        let ci_own = ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER);
        if let Some(ci) = ci
            && let Some(ci_own) = ci_own
            && usize::from(ci_own.client_playas().base()) == dest as usize
        {
            self.show(ci, false, MessageName::Client(ci));
            if self.from_id == ClientID::CLIENT_ID_SERVER {
                show_local = false;
            }
            ci_to = Some(ci_own);
        }

        /* There is no such client */
        let Some(ci_to) = ci_to else {
            return;
        };

        /* Display the message locally (so you know you have sent it) */
        if let Some(ci) = ci
            && show_local
        {
            if self.from_id == ClientID::CLIENT_ID_SERVER {
                // The sender is the server, so `ci` is `ci_own`.
                self.show(
                    ci,
                    true,
                    MessageName::Text(&company_or_spectators(f, ci_to.client_playas())),
                );
            } else {
                self.send_to(self.from_id, ci_to.client_id(), true, false);
            }
        }
    }

    /// The case `DESTTYPE_BROADCAST`.
    fn to_all(&self) {
        let mut cursor = 0;
        while let Some(client) = next_client(self.f.command, &mut cursor) {
            if status(client.socket) >= ClientStatus::STATUS_AUTHORIZED {
                self.send(client.socket, self.from_id, false);
            }
        }

        self.show_admins();

        if let Some(ci) = ClientInfoRef::get_by_client_id(self.from_id) {
            self.show(ci, false, MessageName::Client(ci));
        }
    }
}

/// The name of the company, or of the spectators where it is no valid one:
/// `GetString(Company::IsValidID(company) ? STR_COMPANY_NAME : STR_NETWORK_SPECTATORS, company)`.
pub(crate) fn company_or_spectators(f: &FrameServices, company: CompanyID) -> Vec<u8> {
    let str = if is_valid_company(f, company) {
        STR_COMPANY_NAME
    } else {
        STR_NETWORK_SPECTATORS
    };
    get_string(str, [Integer(u64::from(company.base()))])
}

/// `NetworkServerSendChat(action, desttype, dest, msg, from_id, data, from_admin)`: send an
/// actual chat message; pass `0` and `false` for the original's defaults of `data` and
/// `from_admin`.
/// - `action`: the action that's performed.
/// - `desttype`: the type of destination.
/// - `dest`: the actual destination index.
/// - `msg`: the actual message.
/// - `from_id`: the origin of the message.
/// - `data`: arbitrary data.
/// - `from_admin`: whether the origin is an admin or not.
pub(crate) fn network_server_send_chat(
    action: NetworkAction,
    desttype: DestType,
    dest: i32,
    msg: &[u8],
    from_id: ClientID,
    data: i64,
    from_admin: bool,
) {
    let chat = Chat {
        f: crate::command_post::network_frame(),
        action,
        desttype,
        msg,
        from_id,
        data,
        from_admin,
    };
    match desttype {
        DestType::DESTTYPE_CLIENT => {
            chat.to_client(ClientID::from_underlying(dest.cast_unsigned()));
        }
        DestType::DESTTYPE_TEAM => chat.to_team(dest),
        DestType::DESTTYPE_BROADCAST => chat.to_all(),
        _ => {
            debug!(
                net,
                1,
                "Received unknown chat destination type {}; doing broadcast instead",
                desttype.to_underlying()
            );
            chat.to_all();
        }
    }
}

/// `NetworkServerSendExternalChat`: send a chat message from external source.
/// - `source`: name of the source this message came from.
/// - `colour`: `TextColour` to use for the message.
/// - `user`: name of the user who sent the message.
/// - `msg`: the actual message.
fn network_server_send_external_chat(source: &[u8], colour: TextColour, user: &[u8], msg: &[u8]) {
    let f = crate::command_post::network_frame();
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if status(client.socket) >= ClientStatus::STATUS_AUTHORIZED {
            send_external_chat(f, client.socket, source, colour, user, msg);
        }
    }
    network_text_message(
        NetworkAction::NETWORK_ACTION_EXTERNAL_CHAT,
        colour,
        false,
        MessageName::Text(user),
        msg,
        Text(source),
    );
}

/// What the mutex of a [`PacketWriter`] guards.
struct Savegame {
    /// `cs != nullptr`: whether the socket we are associated with is still there.
    open: bool,
    /// The packet we're currently writing to.
    current: Option<PacketState>,
    /// Total size of the compressed savegame.
    total_size: usize,
    /// Packet queue of the savegame; send these "slowly" to the client. The map size packet goes
    /// in front of the data packets.
    packets: VecDeque<PacketState>,
}

// SAFETY: A packet here owns the bytes that it points to, and its socket is null.
#[expect(unsafe_code, reason = "a packet names its bytes and socket by pointer")]
unsafe impl Send for Savegame {}

/// `PacketWriter`: writing a savegame directly to a number of packets.
///
/// The socket holds one reference, from [`create_savegame`] to [`destroy_savegame`], and the save
/// another. The save thread only writes and finishes, under the mutex, and it never reads the
/// socket: its packets have none until [`PacketWriter::transfer_to_network_queue`] gives them
/// theirs on the game thread.
pub struct PacketWriter {
    /// The room for the MAC in each packet. It cannot change later: the encryption starts before
    /// the client can ask for the map.
    mac: usize,
    /// How many packets are queued, for the look without the mutex: `packets.len()`, stored under
    /// the mutex at every push and pop.
    queued: AtomicUsize,
    /// Mutex for making threaded saving safe.
    savegame: Mutex<Savegame>,
    /// Signal for threaded destruction of this packet writer.
    exit_sig: Condvar,
}

impl PacketWriter {
    /// Create the packet writer. `cs` is the socket handler we're making the packets for.
    fn new(cs: *mut GameSocket) -> Self {
        Self {
            mac: packet::sending_mac_size(socket::base(cs)),
            queued: AtomicUsize::new(0),
            savegame: Mutex::new(Savegame {
                open: true,
                current: None,
                total_size: 0,
                packets: VecDeque::new(),
            }),
            exit_sig: Condvar::new(),
        }
    }

    /// Lock the mutex. A panic aborts, so no holder leaves it poisoned.
    fn lock(&self) -> MutexGuard<'_, Savegame> {
        self.savegame.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `std::make_unique<Packet>(this->cs, type, limit)`, without the socket.
    fn packet(&self, packet_type: PacketGameType, limit: usize) -> PacketState {
        PacketState::new_send(
            limit,
            packet_type.to_underlying(),
            self.mac,
            std::ptr::null_mut(),
        )
    }

    /// `Destroy`: begin the destruction of this packet writer. It can happen in two ways:
    /// in the first case the client disconnected while saving the map. The save has not finished
    /// then. We clear `open`, so the appending fails due to the connection problem, and the save
    /// drops its reference. In the second case the save has finished and dropped its reference
    /// before. In both the socket keeps its own until this has returned, so the last drop, and
    /// with it the end of the packets, comes after the destruction has begun.
    fn destroy(&self) {
        let mut savegame = self.lock();

        savegame.open = false;

        self.exit_sig.notify_all();
        drop(savegame);

        /* Make sure the saving is completely cancelled. Yes,
         * we need to handle the save finish as well as the
         * next connection might just be requesting a map. */
        // The game thread is never the save thread.
        let _ = wait_till_saved();
    }

    /// `TransferToNetworkQueue`: transfer all packets from here to the network's queue while
    /// holding the lock on our mutex. `cs` is the network socket we're writing to. True iff the
    /// last packet of the map has been sent.
    #[expect(unsafe_code, reason = "reads a packet's type behind its MAC")]
    fn transfer_to_network_queue(&self, cs: *mut GameSocket) -> bool {
        /* Check for the queue being empty or not, without the lock on our mutex. */
        if self.queued.load(Ordering::Relaxed) == 0 {
            return false;
        }

        let mut savegame = self.lock();

        while let Some(mut p) = savegame.packets.pop_front() {
            self.queued.store(savegame.packets.len(), Ordering::Relaxed);
            p.socket = socket::base(cs);
            // SAFETY: The packet is live, and its socket is the caller's.
            let packet_type = unsafe { packet::get_type(&raw const p) };
            let last_packet = PacketGameType::from_underlying(packet_type)
                == PacketGameType::PACKET_SERVER_MAP_DONE;
            packet_send(cs, p);

            if last_packet {
                return true;
            }
        }

        false
    }

    /// Lock the mutex for the save. We want to abort the saving when the socket is closed.
    fn lock_open(&self) -> Result<MutexGuard<'_, Savegame>, SaveLoadError> {
        let savegame = self.lock();
        if savegame.open {
            Ok(savegame)
        } else {
            Err(SaveLoadError::new(STR_NETWORK_ERROR_LOSTCONNECTION, ""))
        }
    }

    /// Change the queue under the mutex, and publish its new length at once.
    fn queue(&self, savegame: &mut Savegame, change: impl FnOnce(&mut VecDeque<PacketState>)) {
        change(&mut savegame.packets);
        self.queued.store(savegame.packets.len(), Ordering::Relaxed);
    }

    /// `Write`: write a given number of bytes into the packets.
    fn write(&self, buf: &[u8]) -> Result<(), SaveLoadError> {
        let mut savegame = self.lock_open()?;

        let data = || self.packet(PacketGameType::PACKET_SERVER_MAP_DATA, TCP_MTU);
        savegame.current.get_or_insert_with(data);

        let mut left = buf;
        while !left.is_empty() {
            let current = savegame.current.get_or_insert_with(data);
            left = current.send_bytes(left);

            if !current.can_write(1) {
                let full = savegame.current.take();
                self.queue(&mut savegame, |packets| packets.extend(full));
            }
        }

        savegame.total_size = savegame.total_size.wrapping_add(buf.len());
        Ok(())
    }

    /// `Finish`: prepare everything to finish writing the savegame.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's `(uint32_t)this->total_size`"
    )]
    fn finish(&self) -> Result<(), SaveLoadError> {
        let mut savegame = self.lock_open()?;

        /* Make sure the last packet is flushed. */
        let last = savegame.current.take();
        self.queue(&mut savegame, |packets| packets.extend(last));

        /* Add a packet stating that this is the end to the queue. */
        let done = self.packet(PacketGameType::PACKET_SERVER_MAP_DONE, COMPAT_MTU);
        self.queue(&mut savegame, |packets| packets.push_back(done));

        /* Fast-track the size to the client. */
        let mut p = self.packet(PacketGameType::PACKET_SERVER_MAP_SIZE, COMPAT_MTU);
        p.send_uint32(savegame.total_size as u32);
        self.queue(&mut savegame, |packets| packets.push_front(p));
        Ok(())
    }
}

impl Drop for PacketWriter {
    /// Make sure everything is cleaned up.
    fn drop(&mut self) {
        let mut savegame = self.lock();

        while savegame.open {
            savegame = self
                .exit_sig
                .wait(savegame)
                .unwrap_or_else(PoisonError::into_inner);
        }

        /* This must all wait until the Destroy function is called. */

        savegame.packets.clear();
        savegame.current = None;
    }
}

/// The save's reference to the writer.
impl SaveFilter for Arc<PacketWriter> {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        PacketWriter::write(self, buf)
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        PacketWriter::finish(self)
    }
}

/// `this->savegame = std::make_shared<PacketWriter>(this)`. The returned reference is the save's.
pub(crate) fn create_savegame(cs: *mut GameSocket) -> Arc<PacketWriter> {
    let savegame = Arc::new(PacketWriter::new(cs));
    socket::set_savegame(cs, Arc::into_raw(Arc::clone(&savegame)));
    savegame
}

/// `this->savegame->TransferToNetworkQueue()`.
#[expect(unsafe_code, reason = "borrows the socket's writer")]
pub(crate) fn transfer_to_network_queue(cs: *mut GameSocket) -> bool {
    // SAFETY: A socket whose map is being sent holds its reference, which ends in
    // `destroy_savegame` alone; the transfer only appends to the socket's send queue.
    let savegame = unsafe { &*socket::savegame(cs) };
    savegame.transfer_to_network_queue(cs)
}

/// `this->savegame->Destroy()`, then `this->savegame = nullptr`.
#[expect(unsafe_code, reason = "takes the socket's reference back")]
pub(crate) fn destroy_savegame(cs: *mut GameSocket) {
    // SAFETY: The reference that `create_savegame` gave the socket, which takes no other back.
    let savegame = unsafe { Arc::from_raw(socket::savegame(cs)) };
    // The socket keeps its reference until the save has ended.
    savegame.destroy();
    socket::set_savegame(cs, std::ptr::null());
}

/// `TCPListenHandler<ServerNetworkGameSocketHandler, PACKET_SERVER_FULL, PACKET_SERVER_BANNED>`:
/// the listener for the clients of the game.
#[derive(Debug)]
pub(crate) struct ServerNetworkGameSocketHandler<'a>(pub(crate) &'a FrameServices);

impl TCPListenHandler for ServerNetworkGameSocketHandler<'_> {
    type Client = *mut GameSocket;
    const FULL_PACKET: PacketType = PacketGameType::PACKET_SERVER_FULL.to_underlying();
    const BAN_PACKET: PacketType = PacketGameType::PACKET_SERVER_BANNED.to_underlying();

    fn sockets() -> &'static GameState<SocketList> {
        static SOCKETS: GameState<SocketList> = GameState::new(SocketList::new());
        &SOCKETS
    }

    fn get_name() -> &'static str {
        get_name()
    }

    /// `AllowConnection`: whether an connection is allowed or not at this moment.
    #[expect(unsafe_code, reason = "reads the counter that C++ shares")]
    fn allow_connection(&self) -> bool {
        let connection = self.0.connection;
        // SAFETY: The process-lifetime counter, which the game-state mutex serializes.
        let accept = u32::from(unsafe { connection.clients_connected.read() }) < MAX_CLIENTS;

        /* We can't go over the MAX_CLIENTS limit here. However, the
         * pool must have place for all clients and ourself. */
        native_assert!(!accept || (connection.server_can_allocate)() != 0);
        accept
    }

    fn accept_connection(&self, s: Socket, address: &NetworkAddress) {
        let client_id = crate::network_connection::next_client_id();
        (self.0.server_accept)(s.to_service(), address, client_id.to_underlying());
    }

    fn next(&self, cursor: &mut usize) -> Option<*mut GameSocket> {
        next_client(self.0.command, cursor).map(|client| client.socket)
    }

    fn tcp(client: *mut GameSocket) -> *mut NetworkTCPSocketHandler {
        socket::tcp(client)
    }
}

/// `ServerNetworkGameSocketHandler::ValidateClient` for C++: whether the client may join. If not,
/// `s` is closed.
///
/// # Safety
/// `address` is live, and nothing else borrows it.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_server_validate_client(
    f: &FrameServices,
    s: Socket,
    address: *mut NetworkAddress,
) -> u8 {
    // SAFETY: The caller's contract.
    let address = unsafe { &mut *address };
    let handler = ServerNetworkGameSocketHandler(f);
    crate::tcp_listen::validate_client(&handler, s, address).into()
}

/// `~ServerNetworkGameSocketHandler`: clear everything related to this client.
fn clear_client(cs: *mut GameSocket, client_id: ClientID) {
    if let Some(info) = socket::info(cs) {
        info.delete();
    }

    if console::redirect_console_to_client() == client_id {
        console::set_redirect_console_to_client(ClientID::INVALID_CLIENT_ID);
    }
    crate::orders::order_backup_reset_user(client_id.to_underlying());

    if !socket::savegame(cs).is_null() {
        destroy_savegame(cs);
    }

    invalidate_client_list();
}
/// [`clear_client`] for `~ServerNetworkGameSocketHandler`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_server_socket_clear(cs: *mut GameSocket, client_id: u32) {
    clear_client(cs, ClientID::from_underlying(client_id));
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_CHAT`.
///
/// # Safety
/// `cs` is a live server socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_client_chat(
    f: &FrameServices,
    cs: *mut GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(cs) < ClientStatus::STATUS_PRE_ACTIVE {
        /* Illegal call, return error and ignore the packet */
        return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED);
    }

    // SAFETY: This function's contract.
    let (action, desttype, dest) = unsafe {
        (
            NetworkAction::from_underlying(packet::recv_uint8(p)),
            DestType::from_underlying(packet::recv_uint8(p)),
            packet::recv_uint32(p).cast_signed(),
        )
    };

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_CHAT(): action={}, desttype={}, dest={}",
        socket_client_id(f, cs).to_underlying(),
        action.to_underlying(),
        desttype.to_underlying(),
        dest
    );

    // SAFETY: As above.
    let msg = unsafe { packet_recv_text(p, NETWORK_CHAT_LENGTH) };
    // SAFETY: As above.
    let data = unsafe { packet::recv_uint64(p) }.cast_signed();

    match action {
        NetworkAction::NETWORK_ACTION_CHAT
        | NetworkAction::NETWORK_ACTION_CHAT_CLIENT
        | NetworkAction::NETWORK_ACTION_CHAT_COMPANY => {
            network_server_send_chat(
                action,
                desttype,
                dest,
                &msg,
                socket_client_id(f, cs),
                data,
                false,
            );
        }
        _ => {
            let ci = socket::info(cs).expect("a client past its welcome has its info");
            iconsole_print!(
                CC_WARNING,
                "Kicking client #{} (IP: {}) due to unknown chact action.",
                ci.client_id().to_underlying(),
                // SAFETY: The socket is live, and its address does not change.
                Bytes(unsafe { get_client_ip(f, cs) })
            );
            return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
        }
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `this->SendError(error)`.
fn refuse(f: &FrameServices, cs: *mut GameSocket, error: NetworkErrorCode) -> NetworkRecvStatus {
    send_error(f.connection, f, cs, error, EMPTY_TEXT)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_SET_NAME`.
///
/// # Safety
/// `cs` is a live server socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_client_set_name(
    f: &FrameServices,
    cs: *mut GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(cs) != ClientStatus::STATUS_ACTIVE {
        /* Illegal call, return error and ignore the packet */
        return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_SET_NAME()",
        socket_client_id(f, cs).to_underlying()
    );

    // SAFETY: This function's contract.
    let mut client_name = unsafe { packet_recv_text(p, NETWORK_CLIENT_NAME_LENGTH) };
    let ci = socket::info(cs);

    if crate::network_frame::socket_has_quit(cs) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT;
    }

    if let Some(ci) = ci {
        if !crate::network_client::network_is_valid_client_name(&client_name) {
            /* An invalid client name was given. However, the client ensures the name
             * is valid before it is sent over the network, so something went horribly
             * wrong. This is probably someone trying to troll us. */
            return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_INVALID_CLIENT_NAME);
        }

        /* Display change */
        if network_make_client_name_unique(&mut client_name) {
            show_name_change(ci, false, &client_name);
            ci.set_client_name(client_name);
            network_update_client_info(ci.client_id());
        }
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkTextMessage(NETWORK_ACTION_NAME_CHANGE, CC_DEFAULT, self_send, ci->client_name, name)`.
pub(crate) fn show_name_change(ci: ClientInfoRef, self_send: bool, name: &[u8]) {
    network_text_message(
        NetworkAction::NETWORK_ACTION_NAME_CHANGE,
        CC_DEFAULT,
        self_send,
        MessageName::Client(ci),
        name,
        crate::strings_type::StringParameterData::Empty,
    );
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_RCON`. What the command throws stays in the
/// frame; the redirection then stays set, as the original's unwinding leaves it.
///
/// # Safety
/// `cs` is a live server socket, `p` the packet being handled and `frame` the live session frame.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled, a setting and the peer's key"
)]
pub(crate) unsafe fn receive_client_rcon(
    session: &crate::session::Services,
    f: &FrameServices,
    cs: *mut GameSocket,
    p: *mut PacketState,
    frame: *mut crate::session::Frame,
) -> NetworkRecvStatus {
    if status(cs) != ClientStatus::STATUS_ACTIVE {
        return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let client_id = socket_client_id(f, cs);
    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_RCON()",
        client_id.to_underlying()
    );

    // SAFETY: This function's contract.
    let password = unsafe { packet_recv_text(p, NETWORK_PASSWORD_LENGTH) };
    // SAFETY: As above.
    let command = unsafe { packet_recv_text(p, NETWORK_RCONCOMMAND_LENGTH) };

    let network = &settings_client().network;
    // SAFETY: The live settings and the socket's live key, which nothing changes in the search.
    let allowed = unsafe {
        authorized_keys_contain(
            &*network.rcon_authorized_keys.as_ptr(),
            peer_public_key(f, cs),
        )
    };
    // SAFETY: The live setting, which nothing changes before the comparisons end.
    let rcon_password = unsafe { crate::owned_bytes::span(&network.rcon_password).bytes() };
    if allowed {
        /* We are allowed, nothing more to validate. */
    } else if rcon_password.is_empty() {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    } else if rcon_password != password {
        debug!(
            net,
            1,
            "[rcon] Wrong password from client-id {}",
            client_id.to_underlying()
        );
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    debug!(
        net,
        3,
        "[rcon] Client-id {} executed: {}",
        client_id.to_underlying(),
        Bytes(&command)
    );

    console::set_redirect_console_to_client(client_id);
    if iconsole_cmd_exec(&command, 0, (session.console_exception)(frame)).is_err() {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }
    console::set_redirect_console_to_client(ClientID::INVALID_CLIENT_ID);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `this->peer_public_key`.
///
/// # Safety
/// `cs` is a live server socket whose key does not change while the bytes are borrowed.
#[expect(unsafe_code, reason = "borrows the live socket's key")]
pub(crate) unsafe fn peer_public_key<'a>(f: &FrameServices, cs: *mut GameSocket) -> &'a [u8] {
    // SAFETY: The caller's contract.
    unsafe { (f.connection.peer_public_key)(socket::server(cs)).bytes() }
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_MOVE`.
///
/// # Safety
/// `cs` is a live server socket and `p` the packet being handled.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled and the peer's key"
)]
pub(crate) unsafe fn receive_client_move(
    f: &FrameServices,
    cs: *mut GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(cs) != ClientStatus::STATUS_ACTIVE {
        return refuse(f, cs, NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: This function's contract.
    let company_id = CompanyID::from_base(unsafe { packet::recv_uint8(p) });
    let client_id = socket_client_id(f, cs);

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_MOVE(): company_id={}",
        client_id.to_underlying(),
        company_id.base()
    );

    let shared = f.command.company.shared;
    /* Check if the company is valid, we don't allow moving to AI companies */
    if company_id != CompanyID::COMPANY_SPECTATOR
        && !company_base::is_valid_human_id(shared, company_id)
    {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    // SAFETY: The socket's live key, which nothing changes in the search.
    let key = unsafe { peer_public_key(f, cs) };
    if company_id != CompanyID::COMPANY_SPECTATOR
        && !CompanyRef::get(shared, company_id).allow_list_contains(key)
    {
        debug!(
            net,
            2,
            "Wrong public key from client-id #{} for company #{}",
            client_id.to_underlying(),
            i32::from(company_id.base()) + 1
        );
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    /* if we get here we can move the client */
    network_server_do_move(client_id, company_id);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

crate::abi::shared_records! {
    fn abi_record;
    /// Simple calculated statistics of a company
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "NetworkCompanyStats" ["network_type"] => pub struct NetworkCompanyStats {
        /// How many vehicles are there of this type?
        pub num_vehicle: [u16; NETWORK_VEH_END],
        /// How many stations are there of this type?
        pub num_station: [u16; NETWORK_VEH_END],
        /// Is this company an AI
        pub ai: bool,
    }
}

/// `NETWORK_VEH_END`, as the bound of an array.
const NETWORK_VEH_END: usize = NetworkVehicleType::NETWORK_VEH_END.to_underlying() as usize;

/// `NetworkCompanyStatsArray`, by `CompanyID`.
type NetworkCompanyStatsArray = [NetworkCompanyStats; MAX_COMPANIES as usize];

/// `NetworkGetCompanyStats`: get the company stats.
fn network_get_company_stats() -> NetworkCompanyStatsArray {
    let s = crate::command_post::company();
    let mut stats = NetworkCompanyStatsArray::default();
    let add = |counts: &mut [u16; NETWORK_VEH_END], r#type: NetworkVehicleType| {
        let count = &mut counts[usize::from(r#type.to_underlying())];
        *count = count.wrapping_add(1);
    };

    /* Go through all vehicles and count the type of vehicles */
    for v in crate::vehicle_base::vehicles(s.shared) {
        if !company_base::is_valid_id(s.shared, v.owner()) || !v.is_primary_vehicle() {
            continue;
        }
        let r#type = match v.r#type() {
            VehicleType::VEH_TRAIN => NetworkVehicleType::NETWORK_VEH_TRAIN,
            VehicleType::VEH_ROAD => {
                if crate::road_stop::is_bus(v) {
                    NetworkVehicleType::NETWORK_VEH_BUS
                } else {
                    NetworkVehicleType::NETWORK_VEH_LORRY
                }
            }
            VehicleType::VEH_AIRCRAFT => NetworkVehicleType::NETWORK_VEH_PLANE,
            VehicleType::VEH_SHIP => NetworkVehicleType::NETWORK_VEH_SHIP,
            _ => continue,
        };
        add(
            &mut stats[usize::from(v.owner().base())].num_vehicle,
            r#type,
        );
    }

    /* Go through all stations and count the types of stations */
    for st in crate::base_station_base::Station::iterate(s.shared) {
        let owner = crate::base_station_base::owner(st);
        if company_base::is_valid_id(s.shared, owner) {
            let npi = &mut stats[usize::from(owner.base())].num_station;
            let facilities = crate::base_station_base::facilities(st);

            for (facility, r#type) in [
                (
                    StationFacility::Train,
                    NetworkVehicleType::NETWORK_VEH_TRAIN,
                ),
                (
                    StationFacility::TruckStop,
                    NetworkVehicleType::NETWORK_VEH_LORRY,
                ),
                (
                    StationFacility::BusStop,
                    NetworkVehicleType::NETWORK_VEH_BUS,
                ),
                (
                    StationFacility::Airport,
                    NetworkVehicleType::NETWORK_VEH_PLANE,
                ),
                (StationFacility::Dock, NetworkVehicleType::NETWORK_VEH_SHIP),
            ] {
                if facilities.test(facility) {
                    add(npi, r#type);
                }
            }
        }
    }

    stats
}

/// `NetworkUpdateClientInfo`: send updated client info of a particular client.
pub(crate) fn network_update_client_info(client_id: ClientID) {
    let Some(ci) = ClientInfoRef::get_by_client_id(client_id) else {
        return;
    };

    debug!(
        desync,
        1,
        "client: {:08x}; {:02x}; {:02x}; {:04x}",
        SignedHex(economy_date().base()),
        economy_date_fract(),
        ci.client_playas().base(),
        client_id.to_underlying()
    );

    let f = crate::command_post::network_frame();
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if status(client.socket) >= ClientStatus::STATUS_AUTHORIZED {
            send_client_info(f, client.socket, ci);
        }
    }

    (f.connection.admin_client_update)(ci.as_ptr());
}

/// `NetworkAutoCleanCompanies`: remove companies that have not been used depending on the
/// `autoclean_companies` setting and values for `autoclean_protected`, which removes any company,
/// and `autoclean_novehicles`, which removes companies without vehicles.
fn network_auto_clean_companies() {
    let s = crate::command_post::company();
    let network = &settings_client().network;
    let mut has_clients = CompanyMask::default();
    let mut has_vehicles = CompanyMask::default();

    if !network.autoclean_companies.get() {
        return;
    }

    /* Detect the active companies */
    for ci in ClientInfoRef::iterate() {
        if company_base::is_valid_id(s.shared, ci.client_playas()) {
            has_clients.set(ci.client_playas());
        }
    }

    if !console::services().network_dedicated() {
        let ci = ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER);
        native_assert!(ci.is_some());
        let ci = ci.expect("a server that plays is one of its own clients");
        if company_base::is_valid_id(s.shared, ci.client_playas()) {
            has_clients.set(ci.client_playas());
        }
    }

    if network.autoclean_novehicles.get() != 0 {
        for c in company_base::iterate(s, 0).map(CompanyRef) {
            if (0..VehicleType::VEH_COMPANY_END.to_underlying()).any(|r#type| {
                c.group_all(VehicleType::from_underlying(r#type))
                    .num_vehicle()
                    != 0
            }) {
                has_vehicles.set(c.index());
            }
        }
    }

    /* Go through all the companies */
    for c in company_base::iterate(s, 0).map(CompanyRef) {
        /* Skip the non-active once */
        if c.is_ai() {
            continue;
        }

        if has_clients.test(c.index()) {
            /* It is not empty, reset the date */
            c.set_months_empty(0);
        } else {
            /* The company is empty for one month more */
            c.set_months_empty(c.months_empty().saturating_add(1));

            /* Is the company empty for autoclean_protected-months? */
            if network.autoclean_protected.get() != 0
                && c.months_empty() > network.autoclean_protected.get()
            {
                /* Shut the company down */
                delete_company(c.index());
                iconsole_print!(
                    CC_INFO,
                    "Auto-cleaned company #{}.",
                    i32::from(c.index().base()) + 1
                );
            }
            /* Is the company empty for autoclean_novehicles-months, and has no vehicles? */
            if network.autoclean_novehicles.get() != 0
                && c.months_empty() > network.autoclean_novehicles.get()
                && !has_vehicles.test(c.index())
            {
                /* Shut the company down */
                delete_company(c.index());
                iconsole_print!(
                    CC_INFO,
                    "Auto-cleaned company #{} with no vehicles.",
                    i32::from(c.index().base()) + 1
                );
            }
        }
    }
}

/// `Command<CMD_COMPANY_CTRL>::Post(CCA_DELETE, company, CRR_AUTOCLEAN, INVALID_CLIENT_ID)`.
fn delete_company(company_id: CompanyID) {
    CmdCompanyCtrl {
        cca: CompanyCtrlAction::CCA_DELETE,
        company_id,
        reason: CompanyRemoveReason::CRR_AUTOCLEAN,
        client_id: ClientID::INVALID_CLIENT_ID,
    }
    .post(STR_NULL, CommandCallback::NONE);
}

/// `NetworkMakeClientNameUnique`: check whether a name is unique, and otherwise try to make it
/// unique. `name` is the name to check/modify. Returns whether an unique name was achieved.
pub(crate) fn network_make_client_name_unique(name: &mut Vec<u8>) -> bool {
    let mut is_name_unique = false;
    let original_name = name.clone();

    let mut number = 1;
    // Something's really wrong when there're more names than clients
    while !is_name_unique && number <= MAX_CLIENTS {
        /* Name already in use */
        is_name_unique = !ClientInfoRef::iterate().any(|ci| ci.has_name(name));
        /* Check if it is the same as the server-name */
        if ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER)
            .is_some_and(|ci| ci.has_name(name))
        {
            is_name_unique = false; // name already in use
        }

        if !is_name_unique {
            /* Try a new name (<name> #1, <name> #2, and so on) */
            *name = format(format_args!("{} #{}", Bytes(&original_name), number));

            /* The constructed client name is larger than the limit,
             * so... bail out as no valid name can be created. */
            if name.len() >= NETWORK_CLIENT_NAME_LENGTH {
                return false;
            }
        }
        number += 1;
    }

    is_name_unique
}

/// `NetworkServerChangeClientName`: change the client name of the given client. Returns whether
/// the name was changed.
fn network_server_change_client_name(client_id: ClientID, new_name: &[u8]) -> bool {
    /* Check if the name's already in use */
    if ClientInfoRef::iterate().any(|ci| ci.has_name(new_name)) {
        return false;
    }

    let Some(ci) = ClientInfoRef::get_by_client_id(client_id) else {
        return false;
    };

    show_name_change(ci, true, new_name);

    ci.set_client_name(new_name.to_vec());

    network_update_client_info(client_id);
    true
}

/// `NetworkRestartMap`: helper function to restart the map.
fn network_restart_map() {
    crate::settings_type::settings_newgame()
        .game_creation
        .generation_seed
        .set(crate::genworld::GENERATE_NEW_SEED);
    let r#abstract = crate::saveload::control::file_to_saveload(|file| file.ftype.r#abstract);
    crate::session::set_switch_mode(match r#abstract {
        AbstractFileType::FT_SAVEGAME | AbstractFileType::FT_SCENARIO => SwitchMode::SM_LOAD_GAME,
        AbstractFileType::FT_HEIGHTMAP => SwitchMode::SM_START_HEIGHTMAP,
        _ => SwitchMode::SM_NEWGAME,
    });
}

/// `_network_restart_map_timer`: timer to restart a network server automatically based on
/// real-time hours played. Initialized at zero to disable until settings are loaded.
static NETWORK_RESTART_MAP_TIMER: timer_game_realtime::IntervalTimer =
    timer_game_realtime::IntervalTimer::new(
        timer_game_realtime::TPeriod {
            period: 0,
            flag: timer_game_realtime::PeriodFlags::UNPAUSED,
        },
        restart_after_hours,
    );

/// The callback of [`NETWORK_RESTART_MAP_TIMER`].
extern "C" fn restart_after_hours(_: *const c_void, _: u32, _: *mut ConsoleException) -> u8 {
    let hours = settings_client().network.restart_hours.get();
    /* If setting is 0, this feature is disabled. */
    if !crate::command_post::network_server() || hours == 0 {
        return 1;
    }

    debug!(net, 3, "Auto-restarting map: {} hours played", hours);
    network_restart_map();
    1
}

/// The milliseconds of an hour.
const MILLISECONDS_PER_HOUR: i64 = 60 * 60 * 1000;

/// `ChangeNetworkRestartTime`: reset the automatic network restart time interval. `reset` is
/// whether to reset the timer to zero.
pub(crate) fn change_network_restart_time(reset: bool) {
    if !crate::command_post::network_server() {
        return;
    }

    NETWORK_RESTART_MAP_TIMER.set_interval(
        timer_game_realtime::TPeriod {
            period: i64::from(settings_client().network.restart_hours.get())
                * MILLISECONDS_PER_HOUR,
            flag: timer_game_realtime::PeriodFlags::UNPAUSED,
        },
        reset,
    );
}

/// `NetworkCheckRestartMapYear`: check if we want to restart the map based on the year.
fn network_check_restart_map_year() {
    let restart_game_year = settings_client().network.restart_game_year.get();
    /* If setting is 0, this feature is disabled. */
    if restart_game_year.base() == 0 {
        return;
    }

    if calendar_year() >= restart_game_year {
        debug!(
            net,
            3,
            "Auto-restarting map: year {} reached",
            calendar_year().base()
        );
        network_restart_map();
    }
}

/// `NetworkAdminUpdate(freq)`.
fn network_admin_update(freq: AdminUpdateFrequency) {
    (crate::command_post::network_frame().connection.admin_update)(freq.to_underlying());
}

/// `if (!_network_server) return;`, then `callback`: the body of each clock's timer, none of which
/// throws.
fn on_server(callback: impl FnOnce()) -> u8 {
    if crate::command_post::network_server() {
        callback();
    }
    1
}

/// A timer of a clock with this trigger and no priority.
const fn interval(
    trigger: Trigger,
    callback: unsafe extern "C" fn(*const c_void, *mut ConsoleException) -> u8,
) -> IntervalTimer {
    IntervalTimer::new(
        TPeriod {
            trigger,
            priority: Priority::NONE,
        },
        callback,
    )
}

/// `_calendar_network_yearly`: calendar yearly "callback". Called whenever the calendar year
/// changes.
static CALENDAR_NETWORK_YEARLY: IntervalTimer = interval(Trigger::YEAR, calendar_yearly);
/// `_economy_network_yearly`: economy yearly "callback". Called whenever the economy year changes.
static ECONOMY_NETWORK_YEARLY: IntervalTimer = interval(Trigger::YEAR, economy_yearly);
/// `_network_quarterly`: quarterly "callback". Called whenever the economy quarter changes.
static NETWORK_QUARTERLY: IntervalTimer = interval(Trigger::QUARTER, quarterly);
/// `_network_monthly`: economy monthly "callback". Called whenever the economy month changes.
static NETWORK_MONTHLY: IntervalTimer = interval(Trigger::MONTH, monthly);
/// `_network_weekly`: economy weekly "callback". Called whenever the economy week changes.
static NETWORK_WEEKLY: IntervalTimer = interval(Trigger::WEEK, weekly);
/// `_economy_network_daily`: daily "callback". Called whenever the economy date changes.
static ECONOMY_NETWORK_DAILY: IntervalTimer = interval(Trigger::DAY, daily);

/// The callback of [`CALENDAR_NETWORK_YEARLY`].
extern "C" fn calendar_yearly(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(network_check_restart_map_year)
}
/// The callback of [`ECONOMY_NETWORK_YEARLY`].
extern "C" fn economy_yearly(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(|| network_admin_update(AdminUpdateFrequency::Annually))
}
/// The callback of [`NETWORK_QUARTERLY`].
extern "C" fn quarterly(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(|| {
        network_auto_clean_companies();
        network_admin_update(AdminUpdateFrequency::Quarterly);
    })
}
/// The callback of [`NETWORK_MONTHLY`].
extern "C" fn monthly(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(|| {
        network_auto_clean_companies();
        network_admin_update(AdminUpdateFrequency::Monthly);
    })
}
/// The callback of [`NETWORK_WEEKLY`].
extern "C" fn weekly(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(|| network_admin_update(AdminUpdateFrequency::Weekly))
}
/// The callback of [`ECONOMY_NETWORK_DAILY`].
extern "C" fn daily(_: *const c_void, _: *mut ConsoleException) -> u8 {
    on_server(|| network_admin_update(AdminUpdateFrequency::Daily))
}

/// Register the server's timers with their clocks, once, while C++ constructs its statics.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_register_timers() {
    NETWORK_RESTART_MAP_TIMER.register();
    CALENDAR_NETWORK_YEARLY.register_calendar();
    for timer in [
        &ECONOMY_NETWORK_YEARLY,
        &NETWORK_QUARTERLY,
        &NETWORK_MONTHLY,
        &NETWORK_WEEKLY,
        &ECONOMY_NETWORK_DAILY,
    ] {
        timer.register_economy();
    }
}

/// `NetworkServerShowStatusToConsole`: show the status message of all clients on the console.
#[expect(unsafe_code, reason = "reads each live socket's lag and address")]
fn network_server_show_status_to_console() {
    const STAT_STR: [&str; ClientStatus::STATUS_END.0 as usize] = [
        "inactive",
        "authorizing",
        "identifying client",
        "checking NewGRFs",
        "authorized",
        "waiting",
        "loading map",
        "map done",
        "ready",
        "active",
    ];

    let f = crate::command_post::network_frame();
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        let cs = client.socket;
        let Some(ci) = socket::info(cs) else {
            continue;
        };
        // SAFETY: The live socket's own record.
        let lag = unsafe { crate::network_frame::calculate_lag(socket::sync(cs)) };

        let status = STAT_STR
            .get(usize::from(status(cs).0))
            .copied()
            .unwrap_or("unknown");
        iconsole_print!(
            CC_INFO,
            "Client #{}  name: '{}'  status: '{}'  frame-lag: {}  company: {}  IP: {}",
            socket_client_id(f, cs).to_underlying(),
            Bytes(&ci.copy_name()),
            status,
            lag,
            company_number(f, ci),
            // SAFETY: The socket is live, and its address does not change.
            Bytes(unsafe { get_client_ip(f, cs) })
        );
    }
}

/// `ci->client_playas + (Company::IsValidID(ci->client_playas) ? 1 : 0)`.
fn company_number(f: &FrameServices, ci: ClientInfoRef) -> i32 {
    let playas = ci.client_playas();
    i32::from(playas.base()) + i32::from(is_valid_company(f, playas))
}

/// `NetworkServerSendConfigUpdate`: send Config Update.
pub(crate) fn network_server_send_config_update() {
    let f = crate::command_post::network_frame();
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if status(client.socket) >= ClientStatus::STATUS_PRE_ACTIVE {
            send_config_update(f, client.socket);
        }
    }
}

/// `NetworkServerDoMove`: handle the tid-bits of moving a client from one company to another.
///
/// `client_id` is the id of the client we want to move and `company_id` the id of the company we
/// want to move the client to.
///
/// # Panics
/// No client has the ID.
pub fn network_server_do_move(client_id: ClientID, company_id: CompanyID) {
    /* Only allow non-dedicated servers and normal clients to be moved */
    if client_id == ClientID::CLIENT_ID_SERVER && console::services().network_dedicated() {
        return;
    }

    let ci = ClientInfoRef::get_by_client_id(client_id);
    native_assert!(ci.is_some());
    let ci = ci.expect("the callers move a client that they know");

    /* No need to waste network resources if the client is in the company already! */
    if ci.client_playas() == company_id {
        return;
    }

    ci.set_client_playas(company_id);

    let f = crate::command_post::network_frame();
    if client_id == ClientID::CLIENT_ID_SERVER {
        crate::company::set_local_company(f.command.company, company_id);
    } else {
        let cs = get_by_client_id(f, client_id).expect("a remote client has its socket");
        /* When the company isn't authorized we can't move them yet. */
        if status(cs) < ClientStatus::STATUS_AUTHORIZED {
            return;
        }
        send_move(f, cs, client_id, company_id);
    }

    /* Announce the client's move. */
    network_update_client_info(client_id);

    let (action, name) = if company_id == CompanyID::COMPANY_SPECTATOR {
        /* The client has joined spectators. */
        (NetworkAction::NETWORK_ACTION_COMPANY_SPECTATOR, Vec::new())
    } else {
        /* The client has joined another company. */
        (
            NetworkAction::NETWORK_ACTION_COMPANY_JOIN,
            get_string(STR_COMPANY_NAME, [Integer(u64::from(company_id.base()))]),
        )
    };
    network_server_send_chat(
        action,
        DestType::DESTTYPE_BROADCAST,
        0,
        &name,
        client_id,
        0,
        false,
    );

    invalidate_client_list();
}

/// `NetworkServerSendRcon`: send an rcon reply to the client.
/// - `client_id`: the identifier of the client.
/// - `colour_code`: the colour of the text.
/// - `string`: the actual reply.
pub(crate) fn network_server_send_rcon(
    client_id: ClientID,
    colour_code: TextColour,
    string: &[u8],
) {
    let f = crate::command_post::network_frame();
    let cs = get_by_client_id(f, client_id)
        .expect("the redirection ends with the client's socket at the latest");
    send_rcon_result(f, cs, colour_code, string);
}

/// `NetworkCompanyHasClients`: check whether a particular company has clients. Returns whether at
/// least one client is joined to the company.
fn network_company_has_clients(company: CompanyID) -> bool {
    ClientInfoRef::iterate().any(|ci| ci.client_playas() == company)
}

/// `NetworkPrintClients`: print all the clients to the console.
#[expect(unsafe_code, reason = "borrows a live socket's address")]
fn network_print_clients() {
    let f = crate::command_post::network_frame();
    for ci in ClientInfoRef::iterate() {
        let client_id = ci.client_id();
        if crate::command_post::network_server() {
            let ip = if client_id == ClientID::CLIENT_ID_SERVER {
                b"server"
            } else {
                let cs = get_by_client_id(f, client_id).expect("a remote client has its socket");
                // SAFETY: The socket is live, and its address does not change.
                unsafe { get_client_ip(f, cs) }
            };
            iconsole_print!(
                CC_INFO,
                "Client #{}  name: '{}'  company: {}  IP: {}",
                client_id.to_underlying(),
                Bytes(&ci.copy_name()),
                company_number(f, ci),
                Bytes(ip)
            );
        } else {
            iconsole_print!(
                CC_INFO,
                "Client #{}  name: '{}'  company: {}",
                client_id.to_underlying(),
                Bytes(&ci.copy_name()),
                company_number(f, ci)
            );
        }
    }
}

/// `ServerNetworkGameSocketHandler::GetClientName`: get the name of the client, if the user
/// did not send it yet, Client ID is used.
pub(crate) fn get_client_name(f: &FrameServices, cs: *mut GameSocket) -> Vec<u8> {
    if let Some(ci) = socket::info(cs) {
        let name = ci.copy_name();
        if !name.is_empty() {
            return name;
        }
    }

    std::format!("Client #{}", (f.dispatch.client_id)(cs)).into_bytes()
}

/// `NetworkServerNewCompany`: perform all the server specific administration of a new
/// company. `c` is the newly created company and can't be null; `ci` is the client
/// information of the client that made the company and can be null.
pub(crate) fn new_company(c: CompanyRef, ci: Option<ClientInfoRef>) {
    native_assert!(!c.record().is_null());

    if !(crate::command_post::network_frame()
        .command
        .company
        .network_server)()
    {
        return;
    }

    if let Some(ci) = ci {
        /* ci is nullptr when replaying, or for AIs. In neither case there is a client. */
        let index = c.index();
        ci.set_client_playas(index);
        network_update_client_info(ci.client_id());

        /*
         * This function is called from a command, but is only called for the server.
         * The client information is managed out-of-band from the commands, so to not have a
         * different state/president/company name in the different clients, we need to
         * circumvent the normal ::Post logic and go directly to sending the command.
         */
        // `SendNet` takes its arguments by value.
        CmdCompanyAllowListCtrl {
            action: CompanyAllowListCtrlAction::CALCA_ADD,
            public_key: ci.copy_public_key().as_slice(),
        }
        .send_net(STR_NULL, index);
        CmdRenamePresident {
            text: &ci.copy_name(),
        }
        .send_net(STR_NULL, index);

        network_server_send_chat(
            NetworkAction::NETWORK_ACTION_COMPANY_NEW,
            DestType::DESTTYPE_BROADCAST,
            0,
            b"",
            ci.client_id(),
            i64::from(index.base()) + 1,
            false,
        );
    }
}

/* Exports for the C++ faces of network_func.h. */

/// `NetworkServerSendChat` for C++.
///
/// # Safety
/// `msg` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_server_send_chat(
    action: u8,
    desttype: u8,
    dest: i32,
    msg: ByteSpan,
    from_id: u32,
    data: i64,
    from_admin: bool,
) {
    network_server_send_chat(
        NetworkAction::from_underlying(action),
        DestType::from_underlying(desttype),
        dest,
        // SAFETY: The caller's contract.
        unsafe { msg.bytes() },
        ClientID::from_underlying(from_id),
        data,
        from_admin,
    );
}

/// `NetworkServerSendExternalChat` for C++.
///
/// # Safety
/// The texts are readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_server_send_external_chat(
    source: ByteSpan,
    colour: u16,
    user: ByteSpan,
    msg: ByteSpan,
) {
    // SAFETY: The caller's contract.
    let (source, user, msg) = unsafe { (source.bytes(), user.bytes(), msg.bytes()) };
    network_server_send_external_chat(source, TextColour::from_underlying(colour), user, msg);
}

/// `NetworkServerDoMove` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_server_do_move(client_id: u32, company_id: CompanyID) {
    network_server_do_move(ClientID::from_underlying(client_id), company_id);
}

/// `NetworkServerChangeClientName` for C++.
///
/// # Safety
/// `new_name` is readable for the call and no client's own name.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_server_change_client_name(
    client_id: u32,
    new_name: ByteSpan,
) -> u8 {
    u8::from(network_server_change_client_name(
        ClientID::from_underlying(client_id),
        // SAFETY: The caller's contract.
        unsafe { new_name.bytes() },
    ))
}

/// `NetworkServerShowStatusToConsole` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_server_show_status() {
    network_server_show_status_to_console();
}

/// `NetworkPrintClients` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_print_clients() {
    network_print_clients();
}

/// `NetworkCompanyHasClients` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_company_has_clients(company: CompanyID) -> u8 {
    u8::from(network_company_has_clients(company))
}

/// `NetworkGetCompanyStats` for C++, into its caller's array.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_company_stats(stats: &mut NetworkCompanyStatsArray) {
    *stats = network_get_company_stats();
}

#[cfg(test)]
mod tests;
