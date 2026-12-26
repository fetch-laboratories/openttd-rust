/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network_command.cpp` command queues with their send, distribute, sync and execute decisions.
//! Command arguments stay encoded bytes, which the command's entry of `command_table.rs` reads.
//! A callback is its index in the original's table ([`CommandCallback`]); [`CALLBACKS`] says
//! what each takes and where its function is. Queues and records have C layout: the local wait and
//! execution queues are process-wide state, and each socket shell holds its own queues in place.
//! No queue borrow survives a native leaf; entries address queued packets by raw pointer.
#![allow(unsafe_code, missing_docs)]

use crate::cargo_type::{CargoArray, CargoType};
use crate::command::{CommandPosting, PackedResults};
use crate::command_type::{CommandFlag, CommandFlags, Commands};
use crate::company_func::set_current_company;
use crate::company_type::CompanyID;
use crate::console_func::iconsole_print;
use crate::console_type::CC_WARNING;
use crate::debug::{Bytes, debug};
use crate::direction_type::DiagDirection;
use crate::endian_buffer::{EndianBufferReader, ReadArg};
use crate::engine_type::EngineID;
use crate::game_state::GameState;
use crate::group_type::GroupID;
use crate::network_connection::ClientInfo;
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkErrorCode, NetworkRecvStatus};
use crate::newgrf_roadstop::RoadStopClassID;
use crate::rail_type::RailType;
use crate::road_type::RoadType;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::signs_type::SignID;
use crate::station_type::{RoadStopType, StationID};
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_type::StringID;
use crate::tcp_game::PacketGameType;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::transport_type::TransportType;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::vehiclelist::VehicleListIdentifier;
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
        /// any callback function executed upon successful completion of the command.
        pub callback: CommandCallback,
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
    pub(crate) fn as_slice(&self) -> &[u8] {
        if self.data.is_null() {
            &[]
        } else {
            // SAFETY: Non-null parts always come from `from_vec`.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        }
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

crate::abi::service_table! {
    fn abi_service_table;
    /// Native leaves for `network_command.cpp`; packet pointers are valid only during the call.
    "OpenTTDNetworkCommandServices" ["network_command"] => pub struct Services {
        /// `NetworkAdminCmdLogging(owner, cp)`.
        pub admin_log: extern "C" fn(*const c_void, *const CommandPacket),
        /// The company table.
        pub company: &'static crate::company::Services = &crate::test_tables::COMPANY,
        /// Calls the native function at an index of the callback table: with the tile, with
        /// the packed arguments and results, or with the packed values of its own parameters,
        /// as [`CallbackForm`] has it.
        pub native_callback: extern "C" fn(u8, u8, *const CommandCost, u32, ByteSpan, ByteSpan),
        /// The frame table.
        pub network: extern "C" fn() -> &'static crate::network_frame::Services,
        /// The client at or after a pool index.
        pub next_client: extern "C" fn(usize, *mut Client) -> bool,
        /// The client info at or after a pool index, which it moves on.
        pub next_info: extern "C" fn(*mut u32) -> *mut c_void,
    }
}

/// What a callback takes after the command and its `CommandCost`.
#[derive(Clone, Copy, Debug)]
enum CallbackForm {
    /// `nullptr`: there is no function.
    None,
    /// `CommandCallback`: the tile. Callback that doesn't need any command arguments.
    Tile,
    /// `CommandCallbackData`: the packed arguments, then the packed results.
    Data,
    /// Parameters of these original types, which are the command's results and then its
    /// arguments, or its results alone.
    Typed(&'static [&'static str]),
}

/// One entry of the callback table.
struct Callback {
    /// What the function takes.
    form: CallbackForm,
    /// Calls the function.
    function: fn(CommandCallback, &Reply<'_>),
}

/// What an executed command hands its callback.
pub(crate) struct Reply<'a> {
    /// The command that was executed.
    pub(crate) cmd: Commands,
    /// The result of the executed command.
    pub(crate) result: Cost<'a>,
    /// The tile of the command action.
    pub(crate) tile: TileIndex,
    /// The command with its arguments and results.
    pub(crate) posting: &'a dyn CommandPosting,
}

impl Reply<'_> {
    /// The packed results.
    fn results(&self) -> PackedResults {
        let mut results = PackedResults::EMPTY;
        self.posting.write_results(&mut results);
        results
    }

    /// The packed values of a typed callback's parameters: the results, then the arguments.
    fn values(&self) -> Vec<u8> {
        let mut values = self.results().as_slice().to_vec();
        values.extend_from_slice(&self.posting.args());
        values
    }
}

/// Calls a callback whose function is C++.
fn native(callback: CommandCallback, reply: &Reply<'_>) {
    let (data, results);
    let (data, results): (&[u8], &[u8]) = match callback.entry().form {
        CallbackForm::None => return,
        CallbackForm::Tile => (&[], &[]),
        CallbackForm::Data => {
            data = reply.posting.args();
            results = reply.results();
            (&data, results.as_slice())
        }
        CallbackForm::Typed(_) => {
            data = reply.values();
            (&data, &[])
        }
    };
    let s = (crate::command_post::services().network)();
    (s.native_callback)(
        callback.0,
        reply.cmd.to_underlying(),
        reply.result.0,
        reply.tile.base(),
        ByteSpan::of(data),
        ByteSpan::of(results),
    );
}

/// One row of [`CALLBACKS`]. `native` names the form of a C++ function; a Rust function is
/// given after `=>`, and a window's port changes the one into the other:
///
/// ```text
/// CcBuildBridge: native(TileIndex, TileIndex, TransportType, u32, u8);
/// CcBuildBridge: (TileIndex, TileIndex, TransportType, u32, u8) => crate::bridge_gui::cc_build_bridge;
/// CcBuildAirport: tile => crate::airport_gui::cc_build_airport;
/// CcAI: data => crate::ai_core::cc_ai;
/// ```
macro_rules! callback {
    (none) => {
        Callback { form: CallbackForm::None, function: |_, _| {} }
    };
    (native tile) => {
        Callback { form: CallbackForm::Tile, function: native }
    };
    (native data) => {
        Callback { form: CallbackForm::Data, function: native }
    };
    (native($($value:ty),+)) => {
        Callback { form: callback!(@typed $($value),+), function: native }
    };
    (tile => $function:path) => {
        Callback {
            form: CallbackForm::Tile,
            function: |_, reply| $function(reply.cmd, reply.result, reply.tile),
        }
    };
    (data => $function:path) => {
        Callback {
            form: CallbackForm::Data,
            function: |_, reply| {
                let (args, results) = (reply.posting.args(), reply.results());
                $function(reply.cmd, reply.result, &args, results.as_slice());
            },
        }
    };
    (($($value:ty),+) => $function:path) => {
        Callback {
            form: callback!(@typed $($value),+),
            function: |_, reply| {
                let values = reply.values();
                let mut r = EndianBufferReader::new(&values);
                $function(reply.cmd, reply.result, $(<$value as ReadArg<'_>>::read(&mut r)),+);
            },
        }
    };
    (@typed $($value:ty),+) => {
        CallbackForm::Typed(&[$(<$value as ReadArg<'static>>::TYPE),+])
    };
}

/// `CommandCallback *`, as its index in `_callback_tuple`. The index goes over the network, so
/// the order of [`CALLBACKS`] never changes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandCallback(u8);

/// The position of the callback `name` in the table.
const fn callback_index(name: &str) -> u8 {
    let mut index = 0;
    while !str_equal(CALLBACK_NAMES[index as usize], name) {
        index += 1;
    }
    index
}

/// `a == b`, in a constant.
const fn str_equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() && a[at] == b[at] {
        at += 1;
    }
    at == a.len() && at == b.len()
}

/// The constants of [`CommandCallback`] and [`CALLBACKS`], from one list of rows.
macro_rules! callbacks {
    ($($(#[$meta:meta])* $name:ident: ($($row:tt)+);)+) => {
        /// The original's name of each callback.
        const CALLBACK_NAMES: &[&str] = &[$(stringify!($name)),+];
        #[expect(
            non_upper_case_globals,
            reason = "the original's function names"
        )]
        #[expect(dead_code, reason = "the callbacks' names, for the windows to post with")]
        impl CommandCallback {
            $($(#[$meta])* #[doc = concat!("`", stringify!($name), "`.")]
            pub(crate) const $name: Self = Self(callback_index(stringify!($name)));)+
        }
        /// Typed list of all possible callbacks.
        static CALLBACKS: &[Callback] = &[$(callback!($($row)+)),+];
    };
}
callbacks! {
    NONE: (none);
    CcBuildPrimaryVehicle: (native(VehicleID, u32, u16, CargoArray));
    CcBuildAirport: (native tile);
    CcBuildBridge: (native(TileIndex, TileIndex, TransportType, u32, u8));
    CcPlaySound_CONSTRUCTION_WATER: (native tile);
    CcBuildDocks: (native tile);
    CcFoundTown: (native tile);
    CcBuildRoadTunnel: (native tile);
    CcBuildRailTunnel: (native tile);
    CcBuildWagon: (native(
        VehicleID, u32, u16, CargoArray, TileIndex, EngineID, bool, CargoType, ClientID
    ));
    CcRoadDepot: (native(TileIndex, RoadType, DiagDirection));
    CcRailDepot: (native(TileIndex, RailType, DiagDirection));
    CcPlaceSign: (native(SignID));
    CcPlaySound_EXPLOSION: (native tile);
    CcPlaySound_CONSTRUCTION_OTHER: (native tile);
    CcPlaySound_CONSTRUCTION_RAIL: (native tile);
    CcStation: (native tile);
    CcTerraform: (native(i64, TileIndex));
    CcAI: (native data);
    CcCloneVehicle: (native(VehicleID));
    CcCreateGroup: (native(GroupID, VehicleType, GroupID));
    CcFoundRandomTown: (native(i64, TownID));
    CcRoadStop: (native(
        TileIndex, u8, u8, RoadStopType, bool, DiagDirection, RoadType, RoadStopClassID, u16,
        StationID, bool
    ));
    CcStartStopVehicle: (native(VehicleID, bool));
    CcGame: (native data);
    CcAddVehicleNewGroup: (native(GroupID, GroupID, VehicleID, bool, VehicleListIdentifier));
    CcMoveStationName: (native(StationID));
    CcMoveWaypointName: (native(StationID));
}

impl CommandCallback {
    /// The callback at `index` of the table, if there is one.
    fn from_index(index: u8) -> Option<Self> {
        (usize::from(index) < CALLBACKS.len()).then_some(Self(index))
    }

    /// The callback's row.
    fn entry(self) -> &'static Callback {
        &CALLBACKS[usize::from(self.0)]
    }

    /// `MakeUnpackNetworkCommandCallback<cmd, callback>() != nullptr`: check if the callback
    /// matches with the command arguments.
    fn matches(self, cmd: Commands) -> bool {
        let CallbackForm::Typed(types) = self.entry().form else {
            // Callback type is CommandCallback or CommandCallbackData.
            return true;
        };
        let entry = crate::command_table::entry(cmd);
        // Callback proc takes all command return values and parameters.
        types.iter().eq(entry.results.iter().chain(entry.args))
            // Callback return is more than CommandCost and the proc takes all return values.
            || (!entry.results.is_empty() && types == entry.results)
    }

    /// Call the callback, if it is not [`CommandCallback::NONE`].
    pub(crate) fn call(self, reply: &Reply<'_>) {
        (self.entry().function)(self, reply);
    }
}

static WAIT: GameState<CommandQueue> = GameState::new(CommandQueue::EMPTY);
static EXECUTION: GameState<CommandQueue> = GameState::new(CommandQueue::EMPTY);

/// `_local_wait_queue` for the commands console's native-test entry.
#[cfg(feature = "native-test-support")]
pub(crate) fn wait_queue() -> *const CommandQueue {
    WAIT.get()
}

/// The packets of `_local_wait_queue`.
#[cfg(test)]
pub(crate) fn queued_for_test() -> Vec<CommandPacket> {
    // SAFETY: The queue is live and cloning calls no leaf.
    unsafe { CommandQueue::edit(WAIT.get(), |queue| queue.clone()) }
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
    callback: CommandCallback,
    company: u8,
    data: ByteSpan,
) {
    // SAFETY: The caller's buffer is live for this entry.
    let data = unsafe { data.bytes() };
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
    callback: CommandCallback,
    company: CompanyID,
    cmd_data: &[u8],
) {
    let mut c = CommandPacket {
        data: CommandData::from_vec(cmd_data.to_vec()),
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
            c.callback = CommandCallback::NONE;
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
            native_assert!((*cp).callback.matches((*cp).cmd));
            crate::command::post_from_net(&(*cp).clone());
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
                (*cp).callback = if own { callback } else { CommandCallback::NONE };
                (*cp).my_cmd = own;
                let c = (*cp).clone();
                CommandQueue::edit(socket::outgoing(client.socket), |queue| queue.push(c));
            }
        }

        (*cp).callback = if owner.is_null() {
            callback
        } else {
            CommandCallback::NONE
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
    let mut to_go = i32::from(settings_client().network.commands_per_frame.get());
    if owner.is_null() {
        /* This is the server, use the commands_per_frame_server setting if higher */
        to_go = to_go.max(i32::from(
            settings_client().network.commands_per_frame_server.get(),
        ));
    }

    /* Not technically the most performant way, but consider clients rarely click more than once per tick. */
    let mut index = 0;
    unsafe {
        while index < (*queue).size {
            let cp = (*queue).data.add(index);
            /* Do not distribute commands when paused and the command is not allowed while paused. */
            if crate::session::pause_mode().any()
                && !crate::command::is_command_allowed_while_paused(commands(), (*cp).cmd)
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

/// The command table.
fn commands() -> &'static crate::services::CommandServices {
    (crate::command_post::services().command)()
}

/// `SanitizeCmdStrings`: validate and sanitize strings in command data. `cmd` is the command
/// this data belongs to.
fn sanitize_cmd_strings(s: &Services, cmd: Commands, data: &[u8]) -> Vec<u8> {
    let flags = CommandFlags::from_base((commands().command_flags)(cmd.to_underlying()));
    let settings =
        StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);
    let settings = if !(s.company.network_server)() && flags.test(CommandFlag::StrCtrl) {
        settings.with(StringValidationSettings::from_element(
            StringValidationSetting::AllowControlCode,
        ))
    } else {
        settings
    };
    let mut sanitized = Vec::new();
    crate::command_table::entry(cmd)
        .unpack(data, |posting| sanitized = posting.sanitized_args(settings));
    sanitized
}

/// `NetworkReplaceCommandClientId`: insert the client ID into a command's packed arguments.
fn network_replace_command_client_id(cmd: Commands, data: &[u8], client_id: ClientID) -> Vec<u8> {
    let mut replaced = Vec::new();
    crate::command_table::entry(cmd).unpack(data, |posting| {
        posting.edit_client_ids(&|data| *data = client_id);
        replaced = posting.args();
    });
    replaced
}

/// `NetworkGameSocketHandler::SendCommand`: sends a command over the network.
/// `p` is the packet to send it in and `cp` the packet to actually send.
#[allow(clippy::cast_possible_truncation)] // Original u16 string ID.
fn send_command_packet(p: &mut crate::packet::State, cp: &CommandPacket) {
    p.send_uint8(cp.company.base());
    p.send_uint16(u16::from(cp.cmd.to_underlying()));
    p.send_uint16(cp.err_msg.base() as u16);
    p.send_buffer(cp.data.as_slice());

    let mut callback = cp.callback;
    if !callback.matches(cp.cmd) {
        debug!(
            net,
            0,
            "Unknown callback for command; no callback sent (command: {})",
            cp.cmd.to_underlying()
        );
        callback = CommandCallback::NONE; // _callback_table[0] == nullptr
    }
    p.send_uint8(callback.0);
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

    send_command_packet(&mut p, cp);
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
    send_command_packet(&mut p, cp);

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
    let commands = commands();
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
        cp.data = CommandData::from_vec(sanitize_cmd_strings(s, cp.cmd, &bytes));
        drop(bytes);

        let callback = CommandCallback::from_index(packet::recv_uint8(p, f.packet));
        let Some(callback) = callback.filter(|callback| callback.matches(cp.cmd)) else {
            return Some("invalid callback");
        };

        cp.callback = callback;
    }
    None
}

/// A default-constructed `CommandPacket`.
fn empty_packet() -> CommandPacket {
    CommandPacket {
        data: CommandData::EMPTY,
        callback: CommandCallback::NONE,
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
    use crate::network_type::{DestType, NetworkAction};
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
        >= usize::from(settings_client().network.max_commands_in_queue.get())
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

    let commands = commands();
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
            >= usize::from(settings_client().network.max_companies.get())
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
        cp.data = CommandData::from_vec(network_replace_command_client_id(
            cp.cmd,
            cp.data.as_slice(),
            ClientID::from_underlying((f.dispatch.client_id)(game)),
        ));
    }
    unsafe {
        CommandQueue::edit(socket::incoming(game), |q| q.push(cp));
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// # Safety
/// `queue` is live and holds parts from this module or zeroes; it is left empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_command_queue_free(queue: *mut CommandQueue) {
    unsafe { CommandQueue::free(queue) };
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
        settings_client().network.max_commands_in_queue.set(16);
        // Company 3 is the only valid company.
        crate::test_kit::valid_companies(&[3]);
        crate::command_post::bind(command_post());
        let shared = Box::leak(Box::new(crate::services::Services {
            company_identity: crate::test_kit::company_identity,
            ..crate::test_tables::SHARED
        }));
        let company = Box::leak(Box::new(crate::company::Services {
            shared,
            network_server: crate::test_tables::const_true0,
            ..crate::test_tables::COMPANY
        }));
        let command = Box::leak(Box::new(Services {
            company,
            next_info: next_joined,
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
        static POST: crate::command_post::Services = crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        };
        const COMPANY: crate::company::Services = crate::company::Services {
            shared: &crate::test_tables::SHARED,
            ..crate::test_tables::COMPANY
        };
        const NETWORK_COMMAND: Services = Services {
            company: &COMPANY,
            ..crate::test_tables::NETWORK_COMMAND
        };
        crate::command_post::bind(&POST);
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

    /// The callbacks, their order and the commands a packet may name them with are the pinned
    /// original's: its `_callback_tuple`, and for each command the entries whose
    /// `MakeUnpackNetworkCommandCallback` is a function. A server drops a client that sends
    /// another pair.
    #[test]
    fn the_network_accepts_the_original_pairs_of_command_and_callback() {
        let sections =
            crate::oracle::parse(include_str!("endian_buffer/command-arguments-oracle.txt"));
        crate::oracle::check(
            &sections,
            "callback",
            CALLBACK_NAMES.iter().map(|&name| {
                let name = if name == "NONE" { "nullptr" } else { name };
                (name.to_owned(), name.to_owned())
            }),
        );
        assert_eq!(CommandCallback::from_index(28), None);
        crate::oracle::check(
            &sections,
            "accepted",
            (0..Commands::CMD_END.to_underlying()).map(|cmd| {
                let accepted: Vec<_> = (0..28)
                    .filter(|&index| {
                        let callback = CommandCallback::from_index(index).unwrap();
                        callback.matches(Commands::from_underlying(cmd))
                    })
                    .map(|index| index.to_string())
                    .collect();
                (format!("command {cmd}"), accepted.join(" "))
            }),
        );
    }

    /// A command with packed arguments and results, which nothing runs.
    struct Packed {
        args: &'static [u8],
        results: &'static [u8],
    }
    impl CommandPosting for Packed {
        fn cmd(&self) -> Commands {
            unreachable!()
        }
        fn tile(&self) -> TileIndex {
            unreachable!()
        }
        fn edit_client_ids(&mut self, _: &dyn Fn(&mut ClientID)) {
            unreachable!()
        }
        fn all_client_ids_set(&self) -> bool {
            unreachable!()
        }
        fn args(&self) -> Vec<u8> {
            self.args.to_vec()
        }
        fn sanitized_args(&self, _: StringValidationSettings) -> Vec<u8> {
            unreachable!()
        }
        fn write_results(&self, out: &mut PackedResults) {
            out.data[..self.results.len()].copy_from_slice(self.results);
            out.size = self.results.len();
        }
        fn additional_money(&self) -> i64 {
            unreachable!()
        }
        fn clear_results(&mut self) {
            unreachable!()
        }
        fn run_proc(
            &mut self,
            _: Cost<'_>,
            _: crate::command_type::DoCommandFlags,
            _: *mut crate::script_instance::ScriptUnwind,
        ) -> crate::script_instance::Unwound {
            unreachable!()
        }
    }

    thread_local! {
        static CALLED: std::cell::RefCell<Vec<String>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A row with a Rust function decodes its parameters from the command's results and then
    /// its arguments, so one that takes the results alone gets those. The other two forms get
    /// the tile, and the packed arguments and results.
    #[test]
    fn a_rust_callback_gets_its_values_from_results_and_arguments() {
        fn whole(cmd: Commands, cost: Cost<'_>, id: VehicleID, vt: VehicleType, on: bool) {
            assert!(cost.succeeded());
            CALLED.with_borrow_mut(|c| {
                c.push(format!("{cmd:?} {} {} {on}", id.base(), vt.to_underlying()));
            });
        }
        fn alone(_: Commands, _: Cost<'_>, id: VehicleID) {
            CALLED.with_borrow_mut(|c| c.push(format!("{}", id.base())));
        }
        fn tile(_: Commands, _: Cost<'_>, tile: TileIndex) {
            CALLED.with_borrow_mut(|c| c.push(format!("{}", tile.base())));
        }
        fn data(_: Commands, _: Cost<'_>, args: &[u8], results: &[u8]) {
            CALLED.with_borrow_mut(|c| c.push(format!("{args:?} {results:?}")));
        }
        let rows: [Callback; 4] = [
            callback!((VehicleID, VehicleType, bool) => whole),
            callback!((VehicleID) => alone),
            callback!(tile => tile),
            callback!(data => data),
        ];
        let cost = crate::test_kit::FakeCost::new();
        for row in rows {
            let reply = Reply {
                cmd: Commands::CMD_PAUSE,
                result: cost.cost(),
                tile: TileIndex::from_base(77),
                posting: &Packed {
                    args: &[2, 1],
                    results: &[0x01, 0x02, 0x03, 0x04],
                },
            };
            (row.function)(CommandCallback::NONE, &reply);
        }
        assert_eq!(
            CALLED.take(),
            [
                format!("{:?} 67305985 2 true", Commands::CMD_PAUSE),
                "67305985".to_owned(),
                "77".to_owned(),
                "[2, 1] [1, 2, 3, 4]".to_owned(),
            ]
        );
    }

    /// `SanitizeCmdStrings` validates each `std::string` alone, and keeps the control codes of
    /// encoded strings only on a client and for a command with `StrCtrl`. An `EncodedString`
    /// passes unchanged, also for `CMD_INDUSTRY_SET_PRODUCTION`, which has no `StrCtrl`.
    #[test]
    fn sanitizing_changes_a_string_and_no_encoded_string() {
        thread_local! {
            static KEEPS_CODES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
            static SERVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        extern "C" fn command_flags(_: u8) -> u16 {
            if KEEPS_CODES.get() {
                CommandFlags::from_element(CommandFlag::StrCtrl).base()
            } else {
                0
            }
        }
        extern "C" fn network_server() -> bool {
            SERVER.get()
        }
        const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
            command_flags,
            ..crate::test_tables::COMMANDS
        };
        extern "C" fn command() -> &'static crate::services::CommandServices {
            &COMMANDS
        }
        static POST: crate::command_post::Services = crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        };
        const COMPANY: crate::company::Services = crate::company::Services {
            network_server,
            ..crate::test_tables::COMPANY
        };
        crate::command_post::bind(&POST);
        let s = Services {
            company: &COMPANY,
            ..crate::test_tables::NETWORK_COMMAND
        };
        // `SCC_ENCODED`, a line feed and an unprintable character around two letters.
        let text = b"a\xEE\x80\x80\n\x01b\0";
        let sanitize = |cmd, prefix: &[u8]| {
            let data = [prefix, text].concat();
            sanitize_cmd_strings(&s, cmd, &data)[prefix.len()..].to_vec()
        };
        for (str_ctrl, server) in [(false, false), (false, true), (true, true), (true, false)] {
            KEEPS_CODES.set(str_ctrl);
            SERVER.set(server);
            let expected: &[u8] = if str_ctrl && !server {
                b"a\xEE\x80\x80??b\0"
            } else {
                b"a???b\0"
            };
            let name = sanitize(Commands::CMD_RENAME_PRESIDENT, &[]);
            assert_eq!(name, expected, "{str_ctrl} {server}");
            let news = sanitize(Commands::CMD_INDUSTRY_SET_PRODUCTION, &[7, 0, 16, 1]);
            assert_eq!(news, text);
            let town = sanitize(Commands::CMD_TOWN_SET_TEXT, &[7, 0]);
            assert_eq!(town, text);
        }
    }

    /// `NetworkReplaceCommandClientId` replaces a `ClientID`, whatever it was, and nothing else.
    #[test]
    fn replacing_the_client_id_changes_no_other_argument() {
        let id = ClientID::from_underlying(0x0403_0201);
        assert_eq!(
            network_replace_command_client_id(
                Commands::CMD_COMPANY_CTRL,
                &[1, 9, 2, 5, 5, 5, 5],
                id
            ),
            [1, 9, 2, 1, 2, 3, 4]
        );
        assert_eq!(
            network_replace_command_client_id(
                Commands::CMD_BUILD_VEHICLE,
                &[1, 1, 1, 1, 6, 6, 1, 8, 0, 0, 0, 0],
                id
            ),
            [1, 1, 1, 1, 6, 6, 1, 8, 1, 2, 3, 4]
        );
    }

    fn packet(frame: u32, bytes: &[u8]) -> CommandPacket {
        CommandPacket {
            data: CommandData::from_vec(bytes.to_vec()),
            callback: CommandCallback::NONE,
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
}
