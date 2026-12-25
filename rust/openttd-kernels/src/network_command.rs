/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network_command.cpp` command queues with their send, distribute, sync and execute decisions.
//! Command arguments stay the encoded bytes of the native `CommandTraits` templates, which alone
//! decode them through typed leaves. Queues and records have C layout: the local wait and
//! execution queues are process-wide state, and each socket shell holds its own queues in place.
//! No queue borrow survives a native leaf; entries address queued packets by raw pointer.
#![allow(unsafe_code, missing_docs)]

use crate::command_type::{CommandFlag, CommandFlags, Commands};
use crate::company_func::set_current_company;
use crate::company_type::CompanyID;
use crate::console_func::iconsole_print;
use crate::console_type::CC_WARNING;
use crate::debug::{Bytes, debug};
use crate::endian_buffer::EndianBufferReader;
use crate::game_state::GameState;
use crate::network_connection::ClientInfo;
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{NetworkErrorCode, NetworkRecvStatus};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::tcp_game::PacketGameType;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;

crate::abi::shared_records! {
    fn abi_record;
    /// `CommandDataBuffer` bytes as the raw parts of a Rust `Vec<u8>`; null when never allocated.
    "OpenTTDCommandData" ["probe"] => pub struct CommandData {
        pub data: *mut u8,
        pub size: usize,
        pub capacity: usize,
    }
    /// `CommandPacket`.
    #[derive(Clone)]
    "OpenTTDCommandPacket" ["probe"] => pub struct CommandPacket {
        /// command parameters.
        pub data: CommandData,
        /// any callback function executed upon successful completion of the command; a
        /// `CommandCallback *`, compared and called only by native leaves.
        pub callback: *const c_void,
        /// the frame in which this packet is executed
        pub frame: u32,
        /// string ID of error message to use.
        pub err_msg: StringID,
        /// company that is executing the command
        pub company: CompanyID,
        /// command being executed.
        pub cmd: Commands,
        /// did the command originate from "me"
        pub my_cmd: bool,
    }
    /// `CommandQueue` as the raw parts of a Rust `Vec<CommandPacket>`; null when never allocated.
    "OpenTTDCommandQueue" ["probe"] => pub struct CommandQueue {
        pub data: *mut CommandPacket,
        pub size: usize,
        pub capacity: usize,
    }
    /// One `NetworkClientSocket` resolved once per visit, with its pool index; queues and the
    /// sync record live in the socket shell.
    "OpenTTDNetworkCommandClient" ["probe"] => pub struct Client {
        pub socket: *mut socket::GameSocket,
        pub index: usize,
    }
}

impl CommandData {
    pub(crate) const EMPTY: Self = Self {
        data: null_mut(),
        size: 0,
        capacity: 0,
    };
    fn from_vec(bytes: Vec<u8>) -> Self {
        let mut bytes = ManuallyDrop::new(bytes);
        Self {
            data: bytes.as_mut_ptr(),
            size: bytes.len(),
            capacity: bytes.capacity(),
        }
    }
    fn take(&mut self) -> Vec<u8> {
        let parts = std::mem::replace(self, Self::EMPTY);
        let parts = ManuallyDrop::new(parts);
        if parts.data.is_null() {
            Vec::new()
        } else {
            // SAFETY: Non-null parts always come from `from_vec`.
            unsafe { Vec::from_raw_parts(parts.data, parts.size, parts.capacity) }
        }
    }
    pub(crate) fn span(&self) -> ByteSpan {
        ByteSpan {
            data: self.data,
            size: self.size,
        }
    }
    pub(crate) fn as_slice(&self) -> &[u8] {
        if self.data.is_null() {
            &[]
        } else {
            // SAFETY: Non-null parts always come from `from_vec`.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        }
    }
    /// Grows the bytes by at least one, as `std::vector::push_back`.
    fn grow(&mut self) {
        let mut bytes = self.take();
        bytes.reserve(1);
        *self = Self::from_vec(bytes);
    }
}

impl Drop for CommandData {
    fn drop(&mut self) {
        drop(self.take());
    }
}

impl Clone for CommandData {
    /// `std::vector` copy: exactly `size` bytes, no allocation when empty.
    fn clone(&self) -> Self {
        Self::from_vec(self.as_slice().to_vec())
    }
}

impl CommandQueue {
    pub(crate) const EMPTY: Self = Self {
        data: null_mut(),
        size: 0,
        capacity: 0,
    };
    /// Edits the queue as a `Vec`; panics abort, so the parts are always written back.
    ///
    /// # Safety
    /// `queue` is live and holds parts from this function or `EMPTY`; `edit` calls no leaf.
    unsafe fn edit<R>(queue: *mut Self, edit: impl FnOnce(&mut Vec<CommandPacket>) -> R) -> R {
        unsafe {
            let mut packets = if (*queue).data.is_null() {
                Vec::new()
            } else {
                Vec::from_raw_parts((*queue).data, (*queue).size, (*queue).capacity)
            };
            let result = edit(&mut packets);
            let mut packets = ManuallyDrop::new(packets);
            (*queue).data = packets.as_mut_ptr();
            (*queue).size = packets.len();
            (*queue).capacity = packets.capacity();
            result
        }
    }
    /// Frees the queue and leaves it empty.
    ///
    /// # Safety
    /// `queue` is live and holds parts from `edit` or `EMPTY`.
    unsafe fn free(queue: *mut Self) {
        unsafe {
            drop(Self::edit(queue, std::mem::take));
            *queue = Self::EMPTY;
        }
    }
}

/// Native leaves for `network_command.cpp`; see `network_command_ffi.h`.
#[repr(C)]
pub struct Services {
    pub admin_log: extern "C" fn(*const c_void, *const CommandPacket),
    pub callback: extern "C" fn(usize) -> *const c_void,
    pub callback_count: usize,
    pub company: &'static crate::company::Services,
    pub execute: extern "C" fn(*const CommandPacket, usize),
    pub has_unpack: extern "C" fn(u8, usize) -> bool,
    pub network: extern "C" fn() -> &'static crate::network_frame::Services,
    pub next_client: extern "C" fn(usize, *mut Client) -> bool,
    pub next_info: extern "C" fn(*mut u32) -> *mut c_void,
    pub replace_client_id: extern "C" fn(u8, ByteSpan, u32) -> CommandData,
    pub sanitize_strings: extern "C" fn(u8, ByteSpan) -> CommandData,
}

static WAIT: GameState<CommandQueue> = GameState::new(CommandQueue::EMPTY);
static EXECUTION: GameState<CommandQueue> = GameState::new(CommandQueue::EMPTY);

/// `_local_wait_queue` for the commands console's native-test entry.
#[cfg(feature = "native-test-support")]
pub(crate) fn wait_queue() -> *const CommandQueue {
    WAIT.get()
}

/// `_local_wait_queue.clear()`, as `free_local_command_queue` clears it.
#[cfg(feature = "native-test-support")]
pub(crate) fn clear_wait_queue() {
    // SAFETY: The queue is live and clearing calls no leaf.
    unsafe { CommandQueue::edit(WAIT.get(), Vec::clear) };
}

pub(crate) fn next_client(s: &Services, cursor: &mut usize) -> Option<Client> {
    let mut client = Client {
        socket: null_mut(),
        index: 0,
    };
    (s.next_client)(*cursor, &raw mut client).then(|| {
        *cursor = client.index + 1;
        client
    })
}

/// `NetworkSendCommand` for the native command facade.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_send_command(
    s: &Services,
    cmd: u8,
    err_msg: u32,
    callback: *const c_void,
    company: u8,
    data: ByteSpan,
) {
    send_command(
        s,
        Commands::from_underlying(cmd),
        StringID::from_base(err_msg),
        callback,
        CompanyID::from_base(company),
        data,
    );
}

/// `NetworkSendCommand`: prepare a `DoCommand` to be send over the network.
/// `cmd` is the command to execute (a CMD_* value), `err_message` the message prefix to show on
/// error, `callback` a callback function to call after the command is finished, `company` the
/// company that wants to send the command and `cmd_data` the command proc arguments.
pub(crate) fn send_command(
    s: &Services,
    cmd: Commands,
    err_message: StringID,
    callback: *const c_void,
    company: CompanyID,
    cmd_data: ByteSpan,
) {
    let bytes = if cmd_data.size == 0 {
        Vec::new()
    } else {
        // SAFETY: The caller's buffer is live for this entry.
        unsafe { std::slice::from_raw_parts(cmd_data.data, cmd_data.size) }.to_vec()
    };
    let mut c = CommandPacket {
        data: CommandData::from_vec(bytes),
        callback,
        frame: 0,
        err_msg: err_message,
        company,
        cmd,
        my_cmd: false,
    };

    if (s.company.network_server)() {
        /* If we are the server, we queue the command in our 'special' queue.
         *   In theory, we could execute the command right away, but then the
         *   client on the server can do everything 1 tick faster than others.
         *   So to keep the game fair, we delay the command with 1 tick
         *   which gives about the same speed as most clients.
         */
        c.frame = crate::network_frame::frame_counter_max().wrapping_add(1);
        c.my_cmd = true;

        unsafe { CommandQueue::edit(WAIT.get(), |queue| queue.push(c)) };
        return;
    }

    c.frame = 0; // The client can't tell which frame, so just make it 0

    /* Clients send their command to the server and forget all about the packet */
    client_send_command((s.network)(), &c);
}

/// `NetworkSyncCommandQueue`: sync our local command queue to the command queue of the given
/// socket. This is needed for the case where we receive a command
/// before saving the game for a joining client, but without the
/// execution of those commands. Not syncing those commands means
/// that the client will never get them and as such will be in a
/// desynced state from the time it started with joining.
///
/// # Safety
/// `outgoing` is the live queue of a client socket.
pub(crate) unsafe fn sync_command_queue(outgoing: *mut CommandQueue) {
    unsafe {
        let execution = EXECUTION.get();
        for index in 0..(*execution).size {
            let mut c = (*(*execution).data.add(index)).clone();
            c.callback = std::ptr::null();
            CommandQueue::edit(outgoing, |queue| queue.push(c));
        }
    }
}

/// `NetworkExecuteLocalCommandQueue`: execute all commands on the local command queue that ought
/// to be executed this frame.
pub(crate) fn execute_local_command_queue(session: &crate::session::Services, s: &Services) {
    native_assert!(crate::company::is_local_company(session.shared()));

    let company = s.company;
    let queue = if (company.network_server)() {
        EXECUTION.get()
    } else {
        socket::incoming(((s.network)().client_game)())
    };

    let mut executed = 0;
    // SAFETY: Execution never adds to or frees the queue it executes.
    unsafe {
        while executed < (*queue).size {
            let cp = (*queue).data.add(executed);
            /* The queue is always in order, which means
             * that the first element will be executed first. */
            if crate::network_frame::frame_counter() < (*cp).frame {
                break;
            }

            if crate::network_frame::frame_counter() > (*cp).frame {
                /* If we reach here, it means for whatever reason, we've already executed
                 * past the command we need to execute. */
                crate::error_func::fatal_error(
                    session.shared(),
                    "[net] Trying to execute a packet in the past!",
                );
            }

            /* We can execute this command */
            set_current_company((*cp).company);
            (s.execute)(cp, find_callback_index(s, (*cp).callback));
            executed += 1;
        }
        CommandQueue::edit(queue, |queue| drop(queue.drain(..executed)));
    }

    /* Local company may have changed, so we should not restore the old value */
    set_current_company(CompanyID::from_base((company.shared.local_company)()));
}

/// `NetworkFreeLocalCommandQueue`: free the local command queues.
pub(crate) fn free_local_command_queue() {
    unsafe {
        CommandQueue::edit(WAIT.get(), Vec::clear);
        CommandQueue::edit(EXECUTION.get(), Vec::clear);
    }
}

/// `DistributeCommandPacket`: "Send" a particular `CommandPacket` to all clients.
/// `cp` is the command that has to be distributed and `owner` the client that owns the command.
unsafe fn distribute_command_packet(
    s: &Services,
    cp: *mut CommandPacket,
    owner: *const socket::GameSocket,
) {
    unsafe {
        let callback = (*cp).callback;
        (*cp).frame = crate::network_frame::frame_counter_max().wrapping_add(1);

        let mut cursor = 0;
        while let Some(client) = next_client(s, &mut cursor) {
            if server::status(client.socket) >= ClientStatus::STATUS_MAP {
                /* Callbacks are only send back to the client who sent them in the
                 *  first place. This filters that out. */
                let own = client.socket.cast_const() == owner;
                (*cp).callback = if own { callback } else { std::ptr::null() };
                (*cp).my_cmd = own;
                let c = (*cp).clone();
                CommandQueue::edit(socket::outgoing(client.socket), |queue| queue.push(c));
            }
        }

        (*cp).callback = if owner.is_null() {
            callback
        } else {
            std::ptr::null()
        };
        (*cp).my_cmd = owner.is_null();
        let c = (*cp).clone();
        CommandQueue::edit(EXECUTION.get(), |queue| queue.push(c));
    }
}

/// `DistributeQueue`: "Send" a particular `CommandQueue` to all clients.
/// `queue` is the queue of commands that has to be distributed and `owner` the client that owns
/// the commands.
unsafe fn distribute_queue(
    s: &Services,
    queue: *mut CommandQueue,
    owner: *const socket::GameSocket,
) {
    let mut to_go = i32::from(s.company.shared.settings().commands_per_frame());
    if owner.is_null() {
        /* This is the server, use the commands_per_frame_server setting if higher */
        to_go = to_go.max(i32::from(
            s.company.shared.settings().commands_per_frame_server(),
        ));
    }

    /* Not technically the most performant way, but consider clients rarely click more than once per tick. */
    let mut index = 0;
    unsafe {
        while index < (*queue).size {
            let cp = (*queue).data.add(index);
            /* Do not distribute commands when paused and the command is not allowed while paused. */
            if crate::session::pause_mode().any()
                && !crate::command::is_command_allowed_while_paused(commands(s), (*cp).cmd)
            {
                index += 1;
                continue;
            }

            /* Limit the number of commands per client per tick. */
            to_go -= 1;
            if to_go < 0 {
                break;
            }

            distribute_command_packet(s, cp, owner);
            (s.admin_log)(
                if owner.is_null() {
                    std::ptr::null()
                } else {
                    socket::server(owner.cast_mut())
                },
                cp,
            );
            CommandQueue::edit(queue, |queue| drop(queue.remove(index)));
        }
    }
}

/// `NetworkDistributeCommands`: distribute the commands of ourself and the clients.
pub(crate) fn distribute_commands(s: &Services) {
    /* First send the server's commands. */
    unsafe { distribute_queue(s, WAIT.get(), std::ptr::null()) };

    /* Then send the queues of the others. */
    let mut cursor = 0;
    while let Some(client) = next_client(s, &mut cursor) {
        unsafe { distribute_queue(s, socket::incoming(client.socket), client.socket) };
    }
}

/// `NetworkHandleCommandQueue`: handle the command-queue of a socket.
///
/// # Safety
/// `outgoing` is the live queue of `cs`.
pub(crate) unsafe fn handle_command_queue(
    s: &Services,
    cs: *mut socket::GameSocket,
    outgoing: *mut CommandQueue,
) {
    unsafe {
        for index in 0..(*outgoing).size {
            server_send_command((s.network)(), cs, &*(*outgoing).data.add(index));
        }
        CommandQueue::edit(outgoing, Vec::clear);
    }
}

/// `FindCallbackIndex`: the callback index of a callback pointer, or `usize::MAX` if the
/// function wasn't found in the callback list.
fn find_callback_index(s: &Services, callback: *const c_void) -> usize {
    (0..s.callback_count)
        .find(|&i| (s.callback)(i) == callback)
        .unwrap_or(usize::MAX)
}

/// `IsNetworkRegisteredCallback`: ensure that callbacks used when Posting commands are actually
/// registered for the network calls.
fn is_network_registered_callback(s: &Services, callback: *const c_void) -> bool {
    find_callback_index(s, callback) != usize::MAX
}

/// `IsNetworkRegisteredCallback` for the native command facade.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_registered_callback(
    s: &Services,
    callback: *const c_void,
) -> u8 {
    u8::from(is_network_registered_callback(s, callback))
}

fn commands(s: &Services) -> &crate::services::CommandServices {
    ((s.company.shared.command_post)().command)()
}

/// `NetworkGameSocketHandler::SendCommand`: sends a command over the network.
/// `p` is the packet to send it in and `cp` the packet to actually send.
#[allow(clippy::cast_possible_truncation)] // Original u16 string ID and u8 callback encoding.
fn send_command_packet(
    f: &crate::network_frame::Services,
    p: &mut crate::packet::State,
    cp: &CommandPacket,
) {
    let s = f.command;
    p.send_uint8(cp.company.base());
    p.send_uint16(u16::from(cp.cmd.to_underlying()));
    p.send_uint16(cp.err_msg.base() as u16);
    p.send_buffer(cp.data.as_slice());

    let mut callback = find_callback_index(s, cp.callback);
    if callback > usize::from(u8::MAX) || !(s.has_unpack)(cp.cmd.to_underlying(), callback) {
        debug!(
            net,
            0,
            "Unknown callback for command; no callback sent (command: {})",
            cp.cmd.to_underlying()
        );
        callback = 0; // _callback_table[0] == nullptr
    }
    p.send_uint8(callback as u8);
}

/// `ServerNetworkGameSocketHandler::SendCommand`: send a command to the client to execute.
fn server_send_command(
    f: &crate::network_frame::Services,
    cs: *mut socket::GameSocket,
    cp: &CommandPacket,
) -> NetworkRecvStatus {
    use crate::network_frame::{packet_new, packet_send};
    debug!(
        net,
        9,
        "client[{}] SendCommand(): cmd={}",
        (f.dispatch.client_id)(cs),
        cp.cmd.to_underlying()
    );

    let mut p = packet_new(f, cs, PacketGameType::PACKET_SERVER_COMMAND);

    send_command_packet(f, &mut p, cp);
    p.send_uint32(cp.frame);
    p.send_bool(cp.my_cmd);

    packet_send(f, cs, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendCommand`: send a command to the server.
fn client_send_command(
    f: &crate::network_frame::Services,
    cp: &CommandPacket,
) -> NetworkRecvStatus {
    use crate::network_frame::{packet_new, packet_send};
    debug!(
        net,
        9,
        "Client::SendCommand(): cmd={}",
        cp.cmd.to_underlying()
    );

    let my_client = (f.client_game)();
    let mut p = packet_new(f, my_client, PacketGameType::PACKET_CLIENT_COMMAND);
    send_command_packet(f, &mut p, cp);

    packet_send(f, my_client, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkGameSocketHandler::ReceiveCommand`: receives a command from the network.
/// `p` is the packet to read from and `cp` the struct to write the data to; the wire's u16
/// command narrows to the native enum's u8 first. Returns an error message, or `None` when
/// there has been no error.
#[allow(clippy::cast_possible_truncation)] // Native Commands narrows the wire u16 to u8.
fn receive_command(
    f: &crate::network_frame::Services,
    p: *mut crate::packet::State,
    cp: &mut CommandPacket,
) -> Option<&'static str> {
    use crate::packet;
    let s = f.command;
    let commands = commands(s);
    unsafe {
        cp.company = CompanyID::from_base(packet::recv_uint8(p, f.packet));
        cp.cmd = Commands::from_underlying(packet::recv_uint16(p, f.packet) as u8);
        if !(commands.command_valid)(cp.cmd.to_underlying()) {
            return Some("invalid command");
        }
        if CommandFlags::from_base((commands.command_flags)(cp.cmd.to_underlying()))
            .test(CommandFlag::Offline)
        {
            return Some("single-player only command");
        }
        cp.err_msg = StringID::from_base(u32::from(packet::recv_uint16(p, f.packet)));
        let size = packet::recv_buffer_size(p, f.packet);
        let mut bytes = vec![0; size];
        (*p).read_buffer_data(&mut bytes);
        cp.data = (s.sanitize_strings)(
            cp.cmd.to_underlying(),
            ByteSpan {
                data: bytes.as_ptr(),
                size,
            },
        );
        drop(bytes);

        let callback = usize::from(packet::recv_uint8(p, f.packet));
        if callback >= s.callback_count || !(s.has_unpack)(cp.cmd.to_underlying(), callback) {
            return Some("invalid callback");
        }

        cp.callback = (s.callback)(callback);
    }
    None
}

/// A default-constructed `CommandPacket`.
fn empty_packet() -> CommandPacket {
    CommandPacket {
        data: CommandData::EMPTY,
        callback: std::ptr::null(),
        frame: 0,
        err_msg: StringID::from_base(0),
        company: CompanyID::Invalid,
        cmd: Commands::from_underlying(0),
        my_cmd: false,
    }
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_COMMAND`.
pub(crate) fn receive_server(
    f: &crate::network_frame::Services,
    game: *mut socket::GameSocket,
    p: *mut crate::packet::State,
) -> NetworkRecvStatus {
    use crate::network_client::ServerStatus;
    if crate::network_client::status(game) != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let mut cp = empty_packet();
    let err = receive_command(f, p, &mut cp);
    cp.frame = unsafe { crate::packet::recv_uint32(p, f.packet) };
    cp.my_cmd = unsafe { crate::packet::recv_bool(p, f.packet) };

    debug!(
        net,
        9,
        "Client::Receive_SERVER_COMMAND(): cmd={}, frame={}",
        cp.cmd.to_underlying(),
        cp.frame
    );

    if let Some(err) = err {
        iconsole_print!(CC_WARNING, "Dropping server connection due to {}.", err);
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    unsafe {
        CommandQueue::edit(socket::incoming(game), |q| q.push(cp));
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_CLIENT_COMMAND`'s allow-list check: whether the public key of a
/// `CMD_COMPANY_ALLOW_LIST_CTRL`'s arguments is the key of a joined client.
fn is_allow_list_key_joined(f: &crate::network_frame::Services, data: &[u8]) -> bool {
    // `std::get<1>` of `CmdCompanyAllowListCtrl`'s (action, public_key) arguments.
    let mut reader = EndianBufferReader::new(data);
    let _action = reader.read_u8();
    let public_key = reader.read_str();
    let mut cursor = 0;
    loop {
        let info = ClientInfo::from_iteration((f.command.next_info)(&raw mut cursor));
        if info.is_null() {
            return false;
        }
        // SAFETY: The iteration returns live records, and nothing changes a key during the
        // comparison.
        if unsafe { info.public_key(f.connection) } == public_key {
            return true;
        }
    }
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_COMMAND`: the client has done a command and
/// wants us to handle it.
#[allow(clippy::too_many_lines)] // The original ordered command admission/error precedence.
pub(crate) fn receive_client(
    f: &crate::network_frame::Services,
    game: *mut socket::GameSocket,
    p: *mut crate::packet::State,
    work: crate::network_action::Actions,
) -> NetworkRecvStatus {
    use crate::company_type::CompanyCtrlAction;
    use crate::network_type::{ClientID, DestType, NetworkAction};
    let send_error = |error| {
        crate::network_connection::send_error(
            f.connection,
            f,
            game,
            error,
            crate::network_connection::EMPTY_TEXT,
            work,
        )
    };
    /* The client was never joined.. so this is impossible, right?
     *  Ignore the packet, give the client a warning, and close the connection */
    if server::status(game) < ClientStatus::STATUS_DONE_MAP
        || crate::network_frame::socket_has_quit(f, game)
    {
        return send_error(NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let s = f.command;
    if unsafe { (*socket::incoming(game)).size }
        >= usize::from(s.company.shared.settings().max_commands_in_queue())
    {
        return send_error(NetworkErrorCode::NETWORK_ERROR_TOO_MANY_COMMANDS);
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_COMMAND()",
        (f.dispatch.client_id)(game)
    );

    let mut cp = empty_packet();
    let err = receive_command(f, p, &mut cp);

    if crate::network_frame::socket_has_quit(f, game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT;
    }

    let ci = crate::network_connection::ClientInfo::get_info(f.connection, game);
    // SAFETY: A client past `STATUS_DONE_MAP` has its client info for this whole entry, as the
    // original's unchecked `ci->` reads assume.
    let client_id =
        |ci: crate::network_connection::ClientInfo| unsafe { ci.client_id(f.connection) };
    let client_playas =
        |ci: crate::network_connection::ClientInfo| unsafe { ci.client_playas(f.connection) };

    if let Some(err) = err {
        iconsole_print!(
            CC_WARNING,
            "Dropping client #{} (IP: {}) due to {}.",
            client_id(ci).to_underlying(),
            Bytes(unsafe { crate::network_connection::get_client_ip(f, game) }),
            err
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    let commands = commands(s);
    if CommandFlags::from_base((commands.command_flags)(cp.cmd.to_underlying()))
        .test(CommandFlag::Server)
        && client_id(ci) != ClientID::CLIENT_ID_SERVER
    {
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a server only command {}.",
            client_id(ci).to_underlying(),
            Bytes(unsafe { crate::network_connection::get_client_ip(f, game) }),
            cp.cmd.to_underlying()
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_KICKED);
    }

    if !CommandFlags::from_base((commands.command_flags)(cp.cmd.to_underlying()))
        .test(CommandFlag::Spectator)
        && !crate::company_base::is_valid_id(s.company.shared, cp.company)
        && client_id(ci) != ClientID::CLIENT_ID_SERVER
    {
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a non-spectator command {}.",
            client_id(ci).to_underlying(),
            Bytes(unsafe { crate::network_connection::get_client_ip(f, game) }),
            cp.cmd.to_underlying()
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_KICKED);
    }

    /*
     * Only CMD_COMPANY_CTRL is always allowed, for the rest, playas needs
     * to match the company in the packet. If it doesn't, the client has done
     * something pretty naughty (or a bug), and will be kicked
     */
    let cca = if cp.cmd == Commands::CMD_COMPANY_CTRL {
        // `std::get<0>` of `CmdCompanyCtrl`'s arguments.
        CompanyCtrlAction::from_underlying(EndianBufferReader::new(cp.data.as_slice()).read_u8())
    } else {
        CompanyCtrlAction::CCA_NEW
    };
    if !(cp.cmd == Commands::CMD_COMPANY_CTRL
        && cca == CompanyCtrlAction::CCA_NEW
        && client_playas(ci) == CompanyID::COMPANY_NEW_COMPANY)
        && client_playas(ci) != cp.company
    {
        // `PoolID::operator+` promotes to `int`, so a spectator prints as 256.
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a command as another company {}.",
            i32::from(client_playas(ci).base()) + 1,
            Bytes(unsafe { crate::network_connection::get_client_ip(f, game) }),
            i32::from(cp.company.base()) + 1
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_COMPANY_MISMATCH);
    }

    if cp.cmd == Commands::CMD_COMPANY_CTRL {
        if cca != CompanyCtrlAction::CCA_NEW || cp.company != CompanyID::COMPANY_SPECTATOR {
            return send_error(NetworkErrorCode::NETWORK_ERROR_CHEATER);
        }

        /* Check if we are full - else it's possible for spectators to send a CMD_COMPANY_CTRL and the company is created regardless of max_companies! */
        if crate::company_base::get_num_items(s.company)
            >= usize::from(s.company.shared.settings().max_companies())
        {
            crate::network_server::network_server_send_chat(
                NetworkAction::NETWORK_ACTION_SERVER_MESSAGE,
                DestType::DESTTYPE_CLIENT,
                client_id(ci).to_underlying().cast_signed(),
                b"cannot create new company, server full",
                ClientID::CLIENT_ID_SERVER,
                0,
                false,
            );
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }
    }

    if cp.cmd == Commands::CMD_COMPANY_ALLOW_LIST_CTRL {
        /* Maybe the client just got moved before allowing? */
        if client_id(ci) != ClientID::CLIENT_ID_SERVER && client_playas(ci) != cp.company {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }

        /* Only allow clients to add/remove currently joined clients. The server owner does not go via this method, so is allowed to do more. */
        let found = is_allow_list_key_joined(f, cp.data.as_slice());

        /* Maybe the client just left? */
        if !found {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }
    }

    if CommandFlags::from_base((commands.command_flags)(cp.cmd.to_underlying()))
        .test(CommandFlag::ClientID)
    {
        cp.data = (s.replace_client_id)(
            cp.cmd.to_underlying(),
            cp.data.span(),
            (f.dispatch.client_id)(game),
        );
    }
    unsafe {
        CommandQueue::edit(socket::incoming(game), |q| q.push(cp));
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// Grows `data` by at least one byte, as `std::vector::push_back`.
///
/// # Safety
/// `data` is live and holds parts from this module or zeroes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_command_data_grow(data: *mut CommandData) {
    unsafe { (*data).grow() };
}

/// # Safety
/// `data` is live and holds parts from this module or zeroes; it is left empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_command_data_free(data: *mut CommandData) {
    unsafe { drop((*data).take()) };
}

/// # Safety
/// `queue` is live and holds parts from this module or zeroes; it is left empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_command_queue_free(queue: *mut CommandQueue) {
    unsafe { CommandQueue::free(queue) };
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDNetworkCommandServices" ["probe"] => Services {
        admin_log,
        callback,
        callback_count,
        company,
        execute,
        has_unpack,
        network,
        next_client,
        next_info,
        replace_client_id,
        sanitize_strings,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static JOINED_KEYS: std::cell::Cell<&'static [&'static [u8]]> = const { std::cell::Cell::new(&[]) };
    }
    /// Iterates `JOINED_KEYS`, one record per key, at the address one past its index.
    extern "C" fn next_joined(cursor: *mut u32) -> *mut c_void {
        // SAFETY: The caller's cursor is live.
        let index = unsafe { &mut *cursor };
        let keys = JOINED_KEYS.with(std::cell::Cell::get);
        if *index as usize >= keys.len() {
            return null_mut();
        }
        *index += 1;
        std::ptr::without_provenance_mut(*index as usize)
    }
    extern "C" fn joined_key(info: *const c_void) -> ByteSpan {
        let key = JOINED_KEYS.with(std::cell::Cell::get)[info.addr() - 1];
        ByteSpan {
            data: key.as_ptr(),
            size: key.len(),
        }
    }

    /// `CMD_COMPANY_ALLOW_LIST_CTRL`'s flags (`company_cmd.h`).
    extern "C" fn allow_list_flags(_: u8) -> u16 {
        CommandFlags::from_element(CommandFlag::NoEst).base()
    }
    extern "C" fn any_command(cmd: u8) -> bool {
        Commands::from_underlying(cmd) == Commands::CMD_COMPANY_ALLOW_LIST_CTRL
    }
    /// `SanitizeCmdStrings` on the (action, public key) tuple: decoded as
    /// `EndianBufferReader` reads it and encoded again, with the action byte and the key's
    /// terminator the decoding supplies.
    extern "C" fn sanitize(_: u8, data: ByteSpan) -> CommandData {
        let bytes = crate::news_func::testing::bytes(data);
        let mut reader = EndianBufferReader::new(&bytes);
        let action = reader.read_u8();
        let key = reader.read_str();
        CommandData::from_vec(crate::endian_buffer::EndianBufferWriter::from_value(|w| {
            crate::endian_buffer::CommandArg::write(&action, w);
            w.write_string(key);
        }))
    }
    extern "C" fn unpacks(_: u8, _: usize) -> bool {
        true
    }
    extern "C" fn no_callback(_: usize) -> *const c_void {
        std::ptr::null()
    }
    /// The sender's client info: client 7, playing as company 3.
    extern "C" fn sender_info(_: *mut c_void) -> *mut c_void {
        std::ptr::without_provenance_mut(0x70)
    }
    extern "C" fn sender_id(_: *const c_void) -> u32 {
        7
    }
    extern "C" fn sender_playas(_: *const c_void) -> u8 {
        3
    }
    extern "C" fn client_7(_: *mut socket::GameSocket) -> u32 {
        7
    }

    /// Frame services that admit an allow-list command from client 7, playing as company 3,
    /// and iterate `JOINED_KEYS` as the joined clients.
    fn allow_list_services() -> crate::network_frame::Services {
        let commands = Box::leak(Box::new(crate::services::CommandServices {
            command_flags: allow_list_flags,
            command_valid: any_command,
            ..crate::test_tables::COMMANDS
        }));
        let commands: &'static crate::services::CommandServices = commands;
        thread_local! {
            static TABLE: std::cell::Cell<*const crate::services::CommandServices> =
                const { std::cell::Cell::new(std::ptr::null()) };
        }
        TABLE.with(|t| t.set(commands));
        extern "C" fn command() -> &'static crate::services::CommandServices {
            // SAFETY: The leaked table lives for the process.
            TABLE.with(|t| unsafe { &*t.get() })
        }
        let post = Box::leak(Box::new(crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        }));
        let post: &'static crate::command_post::Services = post;
        thread_local! {
            static POST: std::cell::Cell<*const crate::command_post::Services> =
                const { std::cell::Cell::new(std::ptr::null()) };
        }
        POST.with(|t| t.set(post));
        extern "C" fn command_post() -> &'static crate::command_post::Services {
            // SAFETY: The leaked table lives for the process.
            POST.with(|t| unsafe { &*t.get() })
        }
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            max_commands_in_queue: Box::leak(Box::new(16_u16)),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        // Company 3 is the only valid company.
        crate::test_kit::valid_companies(&[3]);
        let shared = Box::leak(Box::new(crate::services::Services {
            command_post,
            company_identity: crate::test_kit::company_identity,
            settings,
            ..crate::test_tables::SHARED
        }));
        let company = Box::leak(Box::new(crate::company::Services {
            shared,
            ..crate::test_tables::COMPANY
        }));
        let command = Box::leak(Box::new(Services {
            callback: no_callback,
            callback_count: 1,
            company,
            has_unpack: unpacks,
            next_info: next_joined,
            sanitize_strings: sanitize,
            ..crate::test_tables::NETWORK_COMMAND
        }));
        let connection = Box::leak(Box::new(crate::network_connection::Services {
            client_id: sender_id,
            client_playas: sender_playas,
            client_public_key: joined_key,
            info: sender_info,
            ..crate::test_tables::NETWORK_CONNECTION
        }));
        let dispatch = Box::leak(Box::new(crate::network_dispatch::Services {
            client_id: client_7,
            ..crate::test_tables::NETWORK_DISPATCH
        }));
        crate::network_frame::Services {
            command,
            connection,
            dispatch,
            packet: crate::packet::test_services(),
            ..crate::test_tables::NETWORK_FRAME
        }
    }

    /// `Receive_CLIENT_COMMAND`'s allow-list check, through the receiver: the key is read as
    /// `EndianBufferReader` reads it and compared in Rust with each joined client's; a command
    /// whose key matches no joined client is dropped and one that matches is queued. A key
    /// that ends at the buffer's end has no NUL; command data that ends before the key reads
    /// the empty key; a shorter or longer key is another key.
    #[test]
    fn allow_list_command_is_queued_only_for_a_joined_clients_key() {
        let f = allow_list_services();
        // Whether the command with these argument bytes is queued.
        let queued = |keys: &'static [&'static [u8]], data: &[u8]| {
            JOINED_KEYS.with(|k| k.set(keys));
            let mut queue = CommandQueue {
                data: null_mut(),
                size: 0,
                capacity: 0,
            };
            let mut game = socket::GameSocket {
                base: null_mut(),
                game: null_mut(),
                incoming: &raw mut queue,
                last_packet_ns: 0,
                outgoing: null_mut(),
                pending: false,
                role: 0,
                server: null_mut(),
                status: ClientStatus::STATUS_ACTIVE.to_underlying(),
                sync: null_mut(),
                tcp: null_mut(),
            };
            let mut p = crate::packet::State::new(100, null_mut());
            p.send_bytes(&[3]);
            p.send_bytes(
                &u16::from(Commands::CMD_COMPANY_ALLOW_LIST_CTRL.to_underlying()).to_le_bytes(),
            );
            p.send_bytes(&0_u16.to_le_bytes());
            p.send_bytes(&u16::try_from(data.len()).unwrap().to_le_bytes());
            p.send_bytes(data);
            p.send_bytes(&[0]);
            // SAFETY: A null owner is never touched: no branch of this command errors.
            let work = unsafe { crate::network_action::Actions::from_storage(null_mut()) };
            let status = receive_client(&f, &raw mut game, &raw mut p, work);
            assert_eq!(status, NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
            let size = queue.size;
            // SAFETY: The queue holds parts from this module.
            unsafe { CommandQueue::edit(&raw mut queue, Vec::clear) };
            size == 1
        };
        let keys: &[&[u8]] = &[b"AB12", b"CD34"];
        assert!(!queued(keys, b"\x01EF56\0"));
        assert!(queued(keys, b"\x01CD34\0"));
        assert!(!queued(keys, b"\x01AB1\0"));
        assert!(!queued(keys, b"\x01AB123\0"));
        assert!(!queued(keys, b"\x01\0"));
        assert!(queued(&[b"AB12", b""], b"\x01\0"));
    }

    /// The reader's edge cases at the allow-list check itself, on argument bytes no sanitizer
    /// has normalized: a key that ends at the buffer's end has no NUL, and command data that
    /// ends before the key reads the empty key.
    #[test]
    fn allow_list_key_reads_unterminated_and_missing_keys() {
        let f = allow_list_services();
        let joined = |keys: &'static [&'static [u8]], data: &[u8]| {
            JOINED_KEYS.with(|k| k.set(keys));
            is_allow_list_key_joined(&f, data)
        };
        let keys: &[&[u8]] = &[b"AB12", b"CD34"];
        assert!(joined(keys, b"\x00AB12"));
        assert!(!joined(keys, b"\x01"));
        assert!(!joined(keys, b""));
        assert!(joined(&[b"AB12", b""], b"\x01"));
        assert!(joined(&[b""], b""));
    }

    /// Frame services whose one valid command, 0x34, is single-player only.
    fn offline_command_services() -> crate::network_frame::Services {
        extern "C" fn command_valid(cmd: u8) -> bool {
            assert_eq!(cmd, 0x34, "the wire's u16 narrows to the native command");
            true
        }
        extern "C" fn command_flags(_: u8) -> u16 {
            CommandFlags::from_element(CommandFlag::Offline).base()
        }
        const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
            command_flags,
            command_valid,
            ..crate::test_tables::COMMANDS
        };
        extern "C" fn command() -> &'static crate::services::CommandServices {
            &COMMANDS
        }
        const POST: crate::command_post::Services = crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        };
        extern "C" fn command_post() -> &'static crate::command_post::Services {
            &POST
        }
        const SHARED: crate::services::Services = crate::services::Services {
            command_post,
            ..crate::test_tables::SHARED
        };
        const COMPANY: crate::company::Services = crate::company::Services {
            shared: &SHARED,
            ..crate::test_tables::COMPANY
        };
        const NETWORK_COMMAND: Services = Services {
            company: &COMPANY,
            ..crate::test_tables::NETWORK_COMMAND
        };
        crate::network_frame::Services {
            command: &NETWORK_COMMAND,
            packet: crate::packet::test_services(),
            ..crate::test_tables::NETWORK_FRAME
        }
    }

    /// A command packet for company 3 and the wire command 0x1234, followed by eight 0xAA.
    fn offline_command_packet() -> crate::packet::State {
        let mut p = crate::packet::State::new(100, std::ptr::null_mut());
        p.send_bytes(&[3]);
        p.send_bytes(&0x1234_u16.to_le_bytes());
        p.send_bytes(&[0xAA; 8]);
        p
    }

    /// `ReceiveCommand` returns the original's literal for a single-player-only command, after
    /// reading the company and the command and before reading anything else.
    #[test]
    fn receive_command_reports_a_single_player_only_command() {
        let f = offline_command_services();
        let mut p = offline_command_packet();
        let mut cp = empty_packet();
        assert_eq!(
            receive_command(&f, &raw mut p, &mut cp),
            Some("single-player only command")
        );
        assert_eq!(
            (cp.company.base(), cp.cmd.to_underlying(), p.position),
            (3, 0x34, 3)
        );
    }

    /// `Receive_SERVER_COMMAND` still reads the frame and `my_cmd` after a decode error, then
    /// prints the warning in the warning colour and reports a malformed packet.
    #[test]
    fn receive_server_warns_of_an_undecodable_command() {
        let f = offline_command_services();
        let mut p = offline_command_packet();
        let mut game = socket::GameSocket {
            base: null_mut(),
            game: null_mut(),
            incoming: null_mut(),
            last_packet_ns: 0,
            outgoing: null_mut(),
            pending: false,
            role: 0,
            server: null_mut(),
            status: crate::network_client::ServerStatus::STATUS_ACTIVE.to_underlying(),
            sync: null_mut(),
            tcp: null_mut(),
        };
        crate::news_func::testing::take();
        assert_eq!(
            receive_server(&f, &raw mut game, &raw mut p),
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET
        );
        assert_eq!(p.position, 8);
        assert_eq!(
            crate::news_func::testing::take(),
            [crate::news_func::testing::Effect::IConsolePrint(
                crate::console_type::CC_WARNING.to_underlying(),
                b"Dropping server connection due to single-player only command.".to_vec()
            )]
        );
    }

    fn packet(frame: u32, bytes: &[u8]) -> CommandPacket {
        CommandPacket {
            data: CommandData::from_vec(bytes.to_vec()),
            callback: std::ptr::null(),
            frame,
            err_msg: StringID::from_base(0),
            company: CompanyID::from_base(0),
            cmd: Commands::from_underlying(0),
            my_cmd: false,
        }
    }

    #[test]
    fn queue_parts_survive_edits_and_moves() {
        let mut queue = CommandQueue::EMPTY;
        let moved = packet(7, &[1, 2, 3]);
        unsafe {
            CommandQueue::edit(&raw mut queue, |q| q.push(moved));
            CommandQueue::edit(&raw mut queue, |q| q.push(packet(8, &[])));
            assert_eq!(queue.size, 2);
            assert_eq!((*queue.data).data.as_slice(), &[1, 2, 3]);
            assert_eq!((*queue.data.add(1)).frame, 8);
            CommandQueue::edit(&raw mut queue, |q| drop(q.remove(0)));
            assert_eq!((*queue.data).frame, 8);
            CommandQueue::free(&raw mut queue);
        }
        assert!(queue.data.is_null() && queue.size == 0 && queue.capacity == 0);
    }

    #[test]
    fn data_grows_from_zeroed_parts_like_push_back() {
        let mut data = CommandData::EMPTY;
        for byte in 0..40u8 {
            unsafe {
                if data.size == data.capacity {
                    data.grow();
                }
                *data.data.add(data.size) = byte;
            }
            data.size += 1;
        }
        let expected: Vec<u8> = (0..40).collect();
        assert_eq!(data.as_slice(), expected.as_slice());
        let copy = data.clone();
        assert_eq!(copy.capacity, 40);
        assert_eq!(copy.as_slice(), data.as_slice());
    }
}
