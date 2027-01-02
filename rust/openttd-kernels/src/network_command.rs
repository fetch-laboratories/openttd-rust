/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network_command.cpp` command queues with their send, distribute, sync and execute decisions.
//! Command arguments stay encoded bytes, which the command's entry of `command_table.rs` reads.
//! A callback is its index in the original's table ([`CommandCallback`]); [`CALLBACKS`] says
//! what each takes and where its function is. The local wait and execution queues are process-wide
//! state, and the record of each socket holds its own queues. No queue borrow survives a native
//! leaf; entries address queued packets by raw pointer.
#![allow(unsafe_code, missing_docs)]

use crate::cargo_type::{CargoArray, CargoType};
use crate::command::{CommandPosting, PackedResults};
use crate::command_type::{CommandCost, CommandFlag, CommandFlags, Commands};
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
use crate::network::network_server;
use crate::network_base::ClientInfoRef;
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkErrorCode, NetworkRecvStatus};
use crate::newgrf_roadstop::RoadStopClassID;
use crate::rail_type::RailType;
use crate::road_type::RoadType;
use crate::services::ByteSpan;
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

/// `CommandQueue`: a "queue" of `CommandPacket`s. Not a queue because, when paused, some commands
/// remain on it. In other words, you do not always pop the first element from this queue.
pub(crate) type CommandQueue = Vec<CommandPacket>;

crate::abi::service_table! {
    fn abi_service_table;
    /// Native leaves for `network_command.cpp`; packet pointers are valid only during the call.
    "OpenTTDNetworkCommandServices" ["network_command"] => pub struct Services {
        /// The company table.
        pub company: &'static crate::company::Services = &crate::test_tables::COMPANY,
        /// Calls the native `CommandCallbackData` function (`CcAI` or `CcGame`) at an index of
        /// the callback table with the packed arguments and results.
        pub native_callback: extern "C" fn(u8, u8, *const CommandCost, ByteSpan, ByteSpan),
        /// The frame table.
        pub network: extern "C" fn() -> &'static crate::network_frame::Services,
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
    /// Parameters of these original types, which are the command's results alone.
    Results(&'static [&'static str]),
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
    pub(crate) result: &'a CommandCost,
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

/// Calls a callback whose function is C++. Only `CommandCallbackData` callbacks (`CcAI`,
/// `CcGame`) stay native.
fn native(callback: CommandCallback, reply: &Reply<'_>) {
    let data = reply.posting.args();
    let results = reply.results();
    let s = (crate::command_post::services().network)();
    (s.native_callback)(
        callback.0,
        reply.cmd.to_underlying(),
        std::ptr::from_ref(reply.result),
        ByteSpan::of(&data),
        ByteSpan::of(results.as_slice()),
    );
}

/// One row of [`CALLBACKS`]. `native data` names a C++ `CommandCallbackData` function (`CcAI` or
/// `CcGame`); every other callback is a Rust function given after `=>`:
///
/// ```text
/// CcBuildBridge: (TileIndex, TileIndex, TransportType, u32, u8) => crate::bridge_gui::cc_build_bridge;
/// CcPlaceSign: results(SignID) => crate::signs_cmd::cc_place_sign;
/// CcBuildAirport: tile => crate::airport_gui::cc_build_airport;
/// CcAI: native data;
/// ```
///
/// `results(...)` decodes directly from stack-backed [`Reply::results`] without serializing
/// command arguments. A function has at most seven parameters. If the original's has more, the
/// row passes on those that it reads, from the reply and the tuple of all values:
///
/// ```text
/// CcBuildWagon: (VehicleID, u32, ..) => |reply, values| crate::train_gui::cc_build_wagon(..);
/// ```
macro_rules! callback {
    (none) => {
        Callback { form: CallbackForm::None, function: |_, _| {} }
    };
    (native data) => {
        Callback { form: CallbackForm::Data, function: native }
    };
    (tile => $function:path) => {
        Callback {
            form: CallbackForm::Tile,
            function: |_, reply| $function(reply.cmd, reply.result, reply.tile),
        }
    };
    (($($value:ty),+) => |$reply:ident, $values:ident| $call:expr) => {
        Callback {
            form: callback!(@typed $($value),+),
            function: |_, $reply| {
                let values = $reply.values();
                let mut r = EndianBufferReader::new(&values);
                let $values = ($(<$value as ReadArg<'_>>::read(&mut r)),+);
                $call
            },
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
    (results($($value:ty),+) => $function:path) => {
        Callback {
            form: CallbackForm::Results(&[$(<$value as ReadArg<'static>>::TYPE),+]),
            function: |_, reply| {
                let results = reply.results();
                let mut r = EndianBufferReader::new(results.as_slice());
                $function(reply.cmd, reply.result, $(<$value as ReadArg<'_>>::read(&mut r)),+);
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
        impl CommandCallback {
            $($(#[$meta])* #[doc = concat!("`", stringify!($name), "`.")]
            pub const $name: Self = Self(callback_index(stringify!($name)));)+
        }
        /// Typed list of all possible callbacks.
        static CALLBACKS: &[Callback] = &[$(callback!($($row)+)),+];
    };
}
callbacks! {
    NONE: (none);
    CcBuildPrimaryVehicle: ((VehicleID, u32, u16, CargoArray) => |reply, values| {
        let (new_veh_id, _, _, _) = values;
        crate::vehicle_gui::cc_build_primary_vehicle(reply.result, new_veh_id);
    });
    CcBuildAirport: (tile => crate::airport_gui::cc_build_airport);
    CcBuildBridge: ((TileIndex, TileIndex, TransportType, u32, u8) => crate::bridge_gui::cc_build_bridge);
    CcPlaySound_CONSTRUCTION_WATER: (tile => crate::dock_gui::cc_play_sound_construction_water);
    CcBuildDocks: (tile => crate::dock_gui::cc_build_docks);
    CcFoundTown: (tile => crate::town_gui::cc_found_town);
    CcBuildRoadTunnel: (tile => crate::road_gui::cc_build_road_tunnel);
    CcBuildRailTunnel: (tile => crate::rail_gui::cc_build_rail_tunnel);
    CcBuildWagon: ((
        VehicleID, u32, u16, CargoArray, TileIndex, EngineID, bool, CargoType, ClientID
    ) => |reply, values| {
        let (new_veh_id, _, _, _, tile, _, _, _, _) = values;
        crate::train_gui::cc_build_wagon(reply.result, new_veh_id, tile);
    });
    CcRoadDepot: ((TileIndex, RoadType, DiagDirection) => crate::road_gui::cc_road_depot);
    CcRailDepot: ((TileIndex, RailType, DiagDirection) => crate::rail_gui::cc_rail_depot);
    CcPlaceSign: (results(SignID) => crate::signs_cmd::cc_place_sign);
    CcPlaySound_EXPLOSION: (tile => crate::main_gui::cc_play_sound_explosion);
    CcPlaySound_CONSTRUCTION_OTHER: (tile => crate::road_gui::cc_play_sound_construction_other);
    CcPlaySound_CONSTRUCTION_RAIL: (tile => crate::rail_gui::cc_play_sound_construction_rail);
    CcStation: (tile => crate::rail_gui::cc_station);
    CcTerraform: ((i64, TileIndex) => crate::terraform_gui::cc_terraform);
    CcAI: (native data);
    CcCloneVehicle: ((VehicleID) => crate::depot_gui::cc_clone_vehicle);
    CcCreateGroup: ((GroupID, VehicleType, GroupID) => crate::group_gui::cc_create_group);
    CcFoundRandomTown: ((i64, TownID) => crate::town_gui::cc_found_random_town);
    CcRoadStop: ((
        TileIndex, u8, u8, RoadStopType, bool, DiagDirection, RoadType, RoadStopClassID, u16,
        StationID, bool
    ) => |reply, values| {
        let (tile, width, length, _, is_drive_through, dir, _, spec_class, spec_index, _, _) =
            values;
        crate::road_gui::cc_road_stop(reply.result, &crate::road_gui::BuiltRoadStop {
            area: crate::tilearea::TileArea::new(tile, width.into(), length.into()),
            is_drive_through,
            dir,
            spec_class,
            spec_index,
        });
    });
    CcStartStopVehicle: ((VehicleID, bool) => crate::vehicle_gui::cc_start_stop_vehicle);
    CcGame: (native data);
    CcAddVehicleNewGroup: ((GroupID, GroupID, VehicleID, bool, VehicleListIdentifier)
        => crate::group_gui::cc_add_vehicle_new_group);
    CcMoveStationName: ((StationID) => crate::station_cmd::cc_move_station_name);
    CcMoveWaypointName: ((StationID) => crate::station_cmd::waypoint::cc_move_waypoint_name);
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
        let entry = crate::command_table::entry(cmd);
        match self.entry().form {
            // Callback type is CommandCallback or CommandCallbackData.
            CallbackForm::None | CallbackForm::Tile | CallbackForm::Data => true,
            // Callback return is more than CommandCost and the proc takes all return values.
            CallbackForm::Results(types) => !entry.results.is_empty() && types == entry.results,
            CallbackForm::Typed(types) => {
                // Callback proc takes all command return values and parameters.
                types.iter().eq(entry.results.iter().chain(entry.args))
                    // Callback return is more than CommandCost and the proc takes all return values.
                    || (!entry.results.is_empty() && types == entry.results)
            }
        }
    }

    /// Call the callback, if it is not [`CommandCallback::NONE`].
    pub(crate) fn call(self, reply: &Reply<'_>) {
        #[cfg(test)]
        if self != Self::NONE {
            tests::record_callback(self, reply);
        }
        (self.entry().function)(self, reply);
    }
}

static WAIT: GameState<CommandQueue> = GameState::new(CommandQueue::new());
static EXECUTION: GameState<CommandQueue> = GameState::new(CommandQueue::new());

/// The packets of `_local_wait_queue`.
#[cfg(test)]
#[expect(unsafe_code, reason = "copies the process-wide queue")]
pub(crate) fn queued_for_test() -> Vec<CommandPacket> {
    // SAFETY: The queue is live and cloning calls no leaf.
    unsafe { (*WAIT.get()).clone() }
}

/// `NetworkSendCommand`: prepare a `DoCommand` to be send over the network.
/// `cmd` is the command to execute (a CMD_* value), `err_message` the message prefix to show on
/// error, `callback` a callback function to call after the command is finished, `company` the
/// company that wants to send the command and `cmd_data` the command proc arguments.
#[expect(unsafe_code, reason = "borrows the process-wide queue")]
pub(crate) fn send_command(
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

    if network_server() {
        /* If we are the server, we queue the command in our 'special' queue.
         *   In theory, we could execute the command right away, but then the
         *   client on the server can do everything 1 tick faster than others.
         *   So to keep the game fair, we delay the command with 1 tick
         *   which gives about the same speed as most clients.
         */
        c.frame = crate::network_frame::frame_counter_max().wrapping_add(1);
        c.my_cmd = true;

        // SAFETY: The game-state mutex serializes the queue; the borrow ends with the statement.
        unsafe { (*WAIT.get()).push(c) };
        return;
    }

    c.frame = 0; // The client can't tell which frame, so just make it 0

    /* Clients send their command to the server and forget all about the packet */
    client_send_command(&c);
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
#[expect(unsafe_code, reason = "walks the process-wide queue")]
pub(crate) unsafe fn sync_command_queue(outgoing: *mut CommandQueue) {
    // SAFETY: The caller's live queue, which is none of the statics; the game-state mutex
    // serializes those.
    unsafe {
        (*outgoing).extend((*EXECUTION.get()).iter().map(|p| {
            let mut c = p.clone();
            c.callback = CommandCallback::NONE;
            c
        }));
    }
}

/// `NetworkExecuteLocalCommandQueue`: execute all commands on the local command queue that ought
/// to be executed this frame.
#[expect(unsafe_code, reason = "takes from the process-wide queue")]
pub(crate) fn execute_local_command_queue(session: &crate::session::Services, s: &Services) {
    native_assert!(crate::company::is_local_company(session.shared()));

    let company = s.company;
    let queue = if network_server() {
        EXECUTION.get()
    } else {
        socket::incoming(crate::network_client::my_client())
    };

    let mut executed = 0;
    // SAFETY: Execution never adds to or frees the queue it executes.
    unsafe {
        while executed < (*queue).len() {
            let cp = &raw const (&*queue)[executed];
            /* The queue is always in order, which means
             * that the first element will be executed first. */
            if crate::network_frame::frame_counter() < (*cp).frame {
                break;
            }

            if crate::network_frame::frame_counter() > (*cp).frame {
                /* If we reach here, it means for whatever reason, we've already executed
                 * past the command we need to execute. */
                crate::error_func::fatal_error("[net] Trying to execute a packet in the past!");
            }

            /* We can execute this command */
            set_current_company((*cp).company);
            native_assert!((*cp).callback.matches((*cp).cmd));
            crate::command::post_from_net(&(*cp).clone());
            executed += 1;
        }
        drop((*queue).drain(..executed));
    }

    /* Local company may have changed, so we should not restore the old value */
    set_current_company(CompanyID::from_base((company.shared.local_company)()));
}

/// `NetworkFreeLocalCommandQueue`: free the local command queues.
#[expect(unsafe_code, reason = "empties the process-wide queues")]
pub(crate) fn free_local_command_queue() {
    // SAFETY: The game-state mutex serializes both queues; each borrow ends with its statement.
    unsafe {
        (*WAIT.get()).clear();
        (*EXECUTION.get()).clear();
    }
}

/// `DistributeCommandPacket`: "Send" a particular `CommandPacket` to all clients.
/// `cp` is the command that has to be distributed and `owner` the client that owns the command.
#[expect(unsafe_code, reason = "reads the packet and its owner")]
unsafe fn distribute_command_packet(cp: *mut CommandPacket, owner: *const socket::GameSocket) {
    unsafe {
        let callback = (*cp).callback;
        (*cp).frame = crate::network_frame::frame_counter_max().wrapping_add(1);

        for client in server::iterate() {
            if server::status(client) >= ClientStatus::STATUS_MAP {
                /* Callbacks are only send back to the client who sent them in the
                 *  first place. This filters that out. */
                let own = client.cast_const() == owner;
                (*cp).callback = if own { callback } else { CommandCallback::NONE };
                (*cp).my_cmd = own;
                let c = (*cp).clone();
                (*server::outgoing(client)).push(c);
            }
        }

        (*cp).callback = if owner.is_null() {
            callback
        } else {
            CommandCallback::NONE
        };
        (*cp).my_cmd = owner.is_null();
        let c = (*cp).clone();
        (*EXECUTION.get()).push(c);
    }
}

/// `DistributeQueue`: "Send" a particular `CommandQueue` to all clients.
/// `queue` is the queue of commands that has to be distributed and `owner` the client that owns
/// the commands.
#[expect(unsafe_code, reason = "takes from the caller's queue")]
unsafe fn distribute_queue(queue: *mut CommandQueue, owner: *const socket::GameSocket) {
    let mut to_go = i32::from(settings_client().network.commands_per_frame.get());
    if owner.is_null() {
        /* This is the server, use the commands_per_frame_server setting if higher */
        to_go = to_go.max(i32::from(
            settings_client().network.commands_per_frame_server.get(),
        ));
    }

    /* Not technically the most performant way, but consider clients rarely click more than once per tick. */
    let mut index = 0;
    // SAFETY: The caller's live queue; distributing a command reaches the queues of the clients
    // alone, and no borrow of an item lasts over its removal.
    unsafe {
        while index < (*queue).len() {
            let cp = &raw mut (&mut *queue)[index];
            /* Do not distribute commands when paused and the command is not allowed while paused. */
            if crate::session::pause_mode().any()
                && !crate::command::is_command_allowed_while_paused((*cp).cmd)
            {
                index += 1;
                continue;
            }

            /* Limit the number of commands per client per tick. */
            to_go -= 1;
            if to_go < 0 {
                break;
            }

            distribute_command_packet(cp, owner);
            let client_id = if owner.is_null() {
                crate::network_client::own_client_id()
            } else {
                socket::client_id(owner)
            };
            crate::network_admin::network_admin_cmd_logging(client_id, &*cp);
            drop((*queue).remove(index));
        }
    }
}

/// `NetworkDistributeCommands`: distribute the commands of ourself and the clients.
#[expect(unsafe_code, reason = "borrows each live socket's queue")]
pub(crate) fn distribute_commands() {
    /* First send the server's commands. */
    // SAFETY: The server's own wait queue, serialized on the main thread; nothing else borrows it.
    unsafe { distribute_queue(WAIT.get(), std::ptr::null()) };

    /* Then send the queues of the others. */
    for client in server::iterate() {
        // SAFETY: The live socket's queue, which nothing else borrows meanwhile.
        unsafe { distribute_queue(socket::incoming(client), client) };
    }
}

/// `NetworkHandleCommandQueue`: handle the command-queue of a socket.
///
/// # Safety
/// `outgoing` is the live queue of `cs`.
#[expect(unsafe_code, reason = "takes from the live socket's queue")]
pub(crate) unsafe fn handle_command_queue(
    cs: *mut socket::GameSocket,
    outgoing: *mut CommandQueue,
) {
    // SAFETY: The caller's live queue; sending a command reaches the send queue of the socket
    // alone.
    unsafe {
        for cp in &*outgoing {
            server_send_command(cs, cp);
        }
        (*outgoing).clear();
    }
}

/// `SanitizeCmdStrings`: validate and sanitize strings in command data. `cmd` is the command
/// this data belongs to.
fn sanitize_cmd_strings(cmd: Commands, data: &[u8]) -> Vec<u8> {
    sanitize_cmd_strings_with_flags(cmd, crate::command_table::get_command_flags(cmd), data)
}

/// [`sanitize_cmd_strings`] with explicit command flags.
fn sanitize_cmd_strings_with_flags(cmd: Commands, flags: CommandFlags, data: &[u8]) -> Vec<u8> {
    let settings =
        StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);
    let settings = if !network_server() && flags.test(CommandFlag::StrCtrl) {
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
fn server_send_command(cs: *mut socket::GameSocket, cp: &CommandPacket) -> NetworkRecvStatus {
    use crate::network_frame::{packet_new, packet_send};
    debug!(
        net,
        9,
        "client[{}] SendCommand(): cmd={}",
        socket::client_id(cs).to_underlying(),
        cp.cmd.to_underlying()
    );

    let mut p = packet_new(cs, PacketGameType::PACKET_SERVER_COMMAND);

    send_command_packet(&mut p, cp);
    p.send_uint32(cp.frame);
    p.send_bool(cp.my_cmd);

    packet_send(cs, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendCommand`: send a command to the server.
fn client_send_command(cp: &CommandPacket) -> NetworkRecvStatus {
    use crate::network_frame::{packet_new, packet_send};
    debug!(
        net,
        9,
        "Client::SendCommand(): cmd={}",
        cp.cmd.to_underlying()
    );

    let my_client = crate::network_client::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_COMMAND);
    send_command_packet(&mut p, cp);

    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkGameSocketHandler::ReceiveCommand`: receives a command from the network.
/// `p` is the packet to read from and `cp` the struct to write the data to; the wire's u16
/// command narrows to the native enum's u8 first. Returns an error message, or `None` when
/// there has been no error.
#[allow(clippy::cast_possible_truncation)] // Native Commands narrows the wire u16 to u8.
fn receive_command(p: *mut crate::packet::State, cp: &mut CommandPacket) -> Option<&'static str> {
    use crate::packet;
    unsafe {
        cp.company = CompanyID::from_base(packet::recv_uint8(p));
        cp.cmd = Commands::from_underlying(packet::recv_uint16(p) as u8);
        if !crate::command_table::is_valid_command(cp.cmd) {
            return Some("invalid command");
        }
        if crate::command_table::get_command_flags(cp.cmd).test(CommandFlag::Offline) {
            return Some("single-player only command");
        }
        cp.err_msg = StringID::from_base(u32::from(packet::recv_uint16(p)));
        let size = packet::recv_buffer_size(p);
        let mut bytes = vec![0; size];
        (*p).read_buffer_data(&mut bytes);
        cp.data = CommandData::from_vec(sanitize_cmd_strings(cp.cmd, &bytes));
        drop(bytes);

        let callback = CommandCallback::from_index(packet::recv_uint8(p));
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
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_server(
    game: *mut socket::GameSocket,
    p: *mut crate::packet::State,
) -> NetworkRecvStatus {
    use crate::network_client::ServerStatus;
    if crate::network_client::status(game) != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let mut cp = empty_packet();
    let err = receive_command(p, &mut cp);
    // SAFETY: The live packet being handled.
    cp.frame = unsafe { crate::packet::recv_uint32(p) };
    // SAFETY: The live packet being handled.
    cp.my_cmd = unsafe { crate::packet::recv_bool(p) };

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

    // SAFETY: The live socket's queue, which nothing else borrows meanwhile.
    unsafe {
        (*socket::incoming(game)).push(cp);
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `Receive_CLIENT_COMMAND`'s allow-list check: whether the public key of a
/// `CMD_COMPANY_ALLOW_LIST_CTRL`'s arguments is the key of a joined client.
fn is_allow_list_key_joined(data: &[u8]) -> bool {
    // `std::get<1>` of `CmdCompanyAllowListCtrl`'s (action, public_key) arguments.
    let mut reader = EndianBufferReader::new(data);
    let _action = reader.read_u8();
    let public_key = reader.read_str();
    ClientInfoRef::iterate().any(|info| info.has_public_key(public_key))
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_COMMAND`: the client has done a command and
/// wants us to handle it.
#[allow(clippy::too_many_lines)] // The original ordered command admission/error precedence.
#[expect(unsafe_code, reason = "grows the live socket's queue")]
pub(crate) fn receive_client(
    f: &crate::network_frame::Services,
    game: *mut socket::GameSocket,
    p: *mut crate::packet::State,
) -> NetworkRecvStatus {
    use crate::company_type::CompanyCtrlAction;
    use crate::network_type::{DestType, NetworkAction};
    let send_error = |error| {
        crate::network_connection::send_error(f, game, error, crate::network_connection::EMPTY_TEXT)
    };
    /* The client was never joined.. so this is impossible, right?
     *  Ignore the packet, give the client a warning, and close the connection */
    if server::status(game) < ClientStatus::STATUS_DONE_MAP
        || crate::network_frame::socket_has_quit(game)
    {
        return send_error(NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    // SAFETY: The live socket's queue; one read.
    if unsafe { (*socket::incoming(game)).len() }
        >= usize::from(settings_client().network.max_commands_in_queue.get())
    {
        return send_error(NetworkErrorCode::NETWORK_ERROR_TOO_MANY_COMMANDS);
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_COMMAND()",
        socket::client_id(game).to_underlying()
    );

    let mut cp = empty_packet();
    let err = receive_command(p, &mut cp);

    if crate::network_frame::socket_has_quit(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT;
    }

    let ci = socket::info(game).expect("a client past `STATUS_DONE_MAP` has its info");

    if let Some(err) = err {
        iconsole_print!(
            CC_WARNING,
            "Dropping client #{} (IP: {}) due to {}.",
            ci.client_id().to_underlying(),
            // SAFETY: The live socket; the text is used before anything changes its address.
            Bytes(unsafe { crate::network_server::get_client_ip(game) }),
            err
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED);
    }

    if crate::command_table::get_command_flags(cp.cmd).test(CommandFlag::Server)
        && ci.client_id() != ClientID::CLIENT_ID_SERVER
    {
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a server only command {}.",
            ci.client_id().to_underlying(),
            // SAFETY: The live socket; the text is used before anything changes its address.
            Bytes(unsafe { crate::network_server::get_client_ip(game) }),
            cp.cmd.to_underlying()
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_KICKED);
    }

    if !crate::command_table::get_command_flags(cp.cmd).test(CommandFlag::Spectator)
        && !crate::company_base::is_valid_id(cp.company)
        && ci.client_id() != ClientID::CLIENT_ID_SERVER
    {
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a non-spectator command {}.",
            ci.client_id().to_underlying(),
            // SAFETY: The live socket; the text is used before anything changes its address.
            Bytes(unsafe { crate::network_server::get_client_ip(game) }),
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
        && ci.client_playas() == CompanyID::COMPANY_NEW_COMPANY)
        && ci.client_playas() != cp.company
    {
        // `PoolID::operator+` promotes to `int`, so a spectator prints as 256.
        iconsole_print!(
            CC_WARNING,
            "Kicking client #{} (IP: {}) due to calling a command as another company {}.",
            i32::from(ci.client_playas().base()) + 1,
            // SAFETY: The live socket; the text is used before anything changes its address.
            Bytes(unsafe { crate::network_server::get_client_ip(game) }),
            i32::from(cp.company.base()) + 1
        );
        return send_error(NetworkErrorCode::NETWORK_ERROR_COMPANY_MISMATCH);
    }

    if cp.cmd == Commands::CMD_COMPANY_CTRL {
        if cca != CompanyCtrlAction::CCA_NEW || cp.company != CompanyID::COMPANY_SPECTATOR {
            return send_error(NetworkErrorCode::NETWORK_ERROR_CHEATER);
        }

        /* Check if we are full - else it's possible for spectators to send a CMD_COMPANY_CTRL and the company is created regardless of max_companies! */
        if crate::company_base::get_num_items()
            >= usize::from(settings_client().network.max_companies.get())
        {
            crate::network_server::network_server_send_chat(
                NetworkAction::NETWORK_ACTION_SERVER_MESSAGE,
                DestType::DESTTYPE_CLIENT,
                ci.client_id().to_underlying().cast_signed(),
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
        if ci.client_id() != ClientID::CLIENT_ID_SERVER && ci.client_playas() != cp.company {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }

        /* Only allow clients to add/remove currently joined clients. The server owner does not go via this method, so is allowed to do more. */
        let found = is_allow_list_key_joined(cp.data.as_slice());

        /* Maybe the client just left? */
        if !found {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }
    }

    if crate::command_table::get_command_flags(cp.cmd).test(CommandFlag::ClientID) {
        cp.data = CommandData::from_vec(network_replace_command_client_id(
            cp.cmd,
            cp.data.as_slice(),
            socket::client_id(game),
        ));
    }
    // SAFETY: The live socket's queue, which nothing else borrows meanwhile.
    unsafe {
        (*socket::incoming(game)).push(cp);
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Take the commands that a server queued for its own execution, with their arguments.
    #[expect(unsafe_code, reason = "empties the process-wide queue")]
    pub(crate) fn take_local_commands() -> Vec<(Commands, Vec<u8>)> {
        // SAFETY: The test's own process, in which nothing else uses the queue.
        let queue = unsafe { std::mem::take(&mut *WAIT.get()) };
        queue
            .iter()
            .map(|cp| (cp.cmd, cp.data.as_slice().to_vec()))
            .collect()
    }

    /// Make clients with these keys the joined ones, whose names and companies nothing reads.
    fn join(keys: &[&[u8]]) {
        crate::network_base::NETWORK_CLIENT_INFO_POOL.clean();
        for (id, key) in (100..).zip(keys) {
            crate::network_base::testing::client(id, b"", CompanyID::COMPANY_SPECTATOR)
                .set_public_key(key.to_vec());
        }
    }

    /// Frame services that admit an allow-list command from client 7, playing as company 3,
    /// whose info the socket names.
    fn allow_list_services() -> (
        crate::test_kit::TestCompanies,
        crate::network_frame::Services,
    ) {
        crate::network::set_network_server(true);
        settings_client().network.max_commands_in_queue.set(16);
        // Company 3 is the only valid company.
        let companies = crate::test_kit::valid_companies(&[3]);
        let shared = Box::leak(Box::new(crate::services::Services {
            company_identity: crate::test_kit::company_identity,
            ..crate::test_tables::SHARED
        }));
        let company = Box::leak(Box::new(crate::company::Services {
            shared,
            ..crate::test_tables::COMPANY
        }));
        let command = Box::leak(Box::new(Services {
            company,
            ..crate::test_tables::NETWORK_COMMAND
        }));
        (companies, crate::network_frame::Services { command })
    }

    /// `Receive_CLIENT_COMMAND`'s allow-list check, through the receiver: the key is read as
    /// `EndianBufferReader` reads it and compared in Rust with each joined client's; a command
    /// whose key matches no joined client is dropped and one that matches is queued. A key
    /// that ends at the buffer's end has no NUL; command data that ends before the key reads
    /// the empty key; a shorter or longer key is another key.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's own records")]
    fn allow_list_command_is_queued_only_for_a_joined_clients_key() {
        let (_companies, f) = allow_list_services();
        // Whether the command with these argument bytes is queued.
        let queued = |keys: &'static [&'static [u8]], data: &[u8]| {
            join(keys);
            let game = server::testing::client(7);
            server::set_status(game, ClientStatus::STATUS_ACTIVE);
            let sender = crate::network_base::testing::client(7, b"", CompanyID::from_base(3));
            sender.set_public_key(b"SENDER".to_vec());
            socket::set_info(game, sender);
            let mut p = crate::packet::State::new(100, crate::network_core::test_socket());
            p.send_bytes(&[3]);
            p.send_bytes(
                &u16::from(Commands::CMD_COMPANY_ALLOW_LIST_CTRL.to_underlying()).to_le_bytes(),
            );
            p.send_bytes(&0_u16.to_le_bytes());
            p.send_bytes(&u16::try_from(data.len()).unwrap().to_le_bytes());
            p.send_bytes(data);
            p.send_bytes(&[0]);
            let status = receive_client(&f, game, &raw mut p);
            assert_eq!(status, NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
            // SAFETY: The live socket's queue.
            let queued = unsafe { (&*socket::incoming(game)).len() };
            queued == 1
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
        let joined = |keys: &'static [&'static [u8]], data: &[u8]| {
            join(keys);
            is_allow_list_key_joined(data)
        };
        let keys: &[&[u8]] = &[b"AB12", b"CD34"];
        assert!(joined(keys, b"\x00AB12"));
        assert!(!joined(keys, b"\x01"));
        assert!(!joined(keys, b""));
        assert!(joined(&[b"AB12", b""], b"\x01"));
        assert!(joined(&[b""], b""));
    }

    /// A command packet for company 3 and the wire command 0x1256 (narrowing to 0x56 =
    /// `CMD_MONEY_CHEAT`, which carries `CommandFlag::Offline`), followed by eight 0xAA.
    fn offline_command_packet() -> crate::packet::State {
        let mut p = crate::packet::State::new(100, crate::network_core::test_socket());
        p.send_bytes(&[3]);
        p.send_bytes(&0x1256_u16.to_le_bytes());
        p.send_bytes(&[0xAA; 8]);
        p
    }

    /// `ReceiveCommand` returns the original's literal for a single-player-only command, after
    /// reading the company and the command and before reading anything else.
    #[test]
    fn receive_command_reports_a_single_player_only_command() {
        let mut p = offline_command_packet();
        let mut cp = empty_packet();
        assert_eq!(
            receive_command(&raw mut p, &mut cp),
            Some("single-player only command")
        );
        assert_eq!(
            (cp.company.base(), cp.cmd.to_underlying(), p.position),
            (3, 0x56, 3)
        );
    }

    /// `Receive_SERVER_COMMAND` still reads the frame and `my_cmd` after a decode error, then
    /// prints the warning in the warning colour and reports a malformed packet.
    #[test]
    fn receive_server_warns_of_an_undecodable_command() {
        let mut p = offline_command_packet();
        let game = crate::network_client::testing::client(
            crate::network_client::ServerStatus::STATUS_ACTIVE,
        );
        crate::news_func::testing::take();
        assert_eq!(
            receive_server(game, &raw mut p),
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
        args: Option<&'static [u8]>,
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
            self.args
                .expect("result-only callback must not serialize command arguments")
                .to_vec()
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
            _: &mut CommandCost,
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
    /// its arguments; a `results(...)` row decodes directly from stack-backed results without
    /// serializing arguments. The other two forms get the tile, and the packed arguments and
    /// results.
    #[test]
    fn a_rust_callback_gets_its_values_from_results_and_arguments() {
        fn whole(cmd: Commands, cost: &CommandCost, id: VehicleID, vt: VehicleType, on: bool) {
            assert!(cost.succeeded());
            CALLED.with_borrow_mut(|c| {
                c.push(format!("{cmd:?} {} {} {on}", id.base(), vt.to_underlying()));
            });
        }
        fn alone(_: Commands, _: &CommandCost, id: VehicleID) {
            CALLED.with_borrow_mut(|c| c.push(format!("{}", id.base())));
        }
        fn sign(_: Commands, _: &CommandCost, id: SignID) {
            CALLED.with_borrow_mut(|c| c.push(format!("sign {}", id.base())));
        }
        fn tile(_: Commands, _: &CommandCost, tile: TileIndex) {
            CALLED.with_borrow_mut(|c| c.push(format!("{}", tile.base())));
        }
        fn data(_: Commands, _: &CommandCost, args: &[u8], results: &[u8]) {
            CALLED.with_borrow_mut(|c| c.push(format!("{args:?} {results:?}")));
        }
        let rows: [Callback; 4] = [
            callback!((VehicleID, VehicleType, bool) => whole),
            callback!((VehicleID) => alone),
            callback!(tile => tile),
            callback!(data => data),
        ];
        let cost = CommandCost::new();
        for row in rows {
            let reply = Reply {
                cmd: Commands::CMD_PAUSE,
                result: &cost,
                tile: TileIndex::from_base(77),
                posting: &Packed {
                    args: Some(&[2, 1]),
                    results: &[0x01, 0x02, 0x03, 0x04],
                },
            };
            (row.function)(CommandCallback::NONE, &reply);
        }
        let result_only = callback!(results(SignID) => sign);
        let reply = Reply {
            cmd: Commands::CMD_PLACE_SIGN,
            result: &cost,
            tile: TileIndex::from_base(77),
            posting: &Packed {
                args: None,
                results: &[0x05, 0x00],
            },
        };
        (result_only.function)(CommandCallback::CcPlaceSign, &reply);
        assert_eq!(
            CALLED.take(),
            [
                format!("{:?} 67305985 2 true", Commands::CMD_PAUSE),
                "67305985".to_owned(),
                "77".to_owned(),
                "[2, 1] [1, 2, 3, 4]".to_owned(),
                "sign 5".to_owned(),
            ]
        );
    }

    /// `SanitizeCmdStrings` validates each `std::string` alone, and keeps the control codes of
    /// encoded strings only on a client and for a command with `StrCtrl`. An `EncodedString`
    /// passes unchanged, also for `CMD_INDUSTRY_SET_PRODUCTION`, which has no `StrCtrl`.
    #[test]
    fn sanitizing_changes_a_string_and_no_encoded_string() {
        // `SCC_ENCODED`, a line feed and an unprintable character around two letters.
        let text = b"a\xEE\x80\x80\n\x01b\0";
        let sanitize_with = |cmd, flags, prefix: &[u8]| {
            let data = [prefix, text].concat();
            sanitize_cmd_strings_with_flags(cmd, flags, &data)[prefix.len()..].to_vec()
        };
        for (str_ctrl, server) in [(false, false), (false, true), (true, true), (true, false)] {
            let flags = if str_ctrl {
                CommandFlags::from_element(CommandFlag::StrCtrl)
            } else {
                CommandFlags::EMPTY
            };
            crate::network::set_network_server(server);
            let expected: &[u8] = if str_ctrl && !server {
                b"a\xEE\x80\x80??b\0"
            } else {
                b"a???b\0"
            };
            let name = sanitize_with(Commands::CMD_RENAME_PRESIDENT, flags, &[]);
            assert_eq!(name, expected, "{str_ctrl} {server}");
            let news = sanitize_with(Commands::CMD_INDUSTRY_SET_PRODUCTION, flags, &[7, 0, 16, 1]);
            assert_eq!(news, text);
            let town = sanitize_with(Commands::CMD_TOWN_SET_TEXT, flags, &[7, 0]);
            assert_eq!(town, text);
        }
        // Direct entry reads the command table's real flags.
        crate::network::set_network_server(false);
        assert_eq!(
            sanitize_cmd_strings(Commands::CMD_RENAME_PRESIDENT, text),
            b"a???b\0"
        );
        let news_data = [&[7, 0, 16, 1][..], text].concat();
        assert_eq!(
            sanitize_cmd_strings(Commands::CMD_INDUSTRY_SET_PRODUCTION, &news_data)[4..],
            *text
        );
        let town_data = [&[7, 0][..], text].concat();
        assert_eq!(
            sanitize_cmd_strings(Commands::CMD_TOWN_SET_TEXT, &town_data)[2..],
            *text
        );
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

    thread_local! {
        static SENT_CLIENT_PACKETS: std::cell::RefCell<Vec<Vec<u8>>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    #[expect(unsafe_code, reason = "reads the test's queued outgoing packet bytes")]
    fn record_client_packet(
        _tcp: *mut crate::network_tcp::NetworkTCPSocketHandler,
        event: &crate::network_tcp::testing::Event<'_>,
    ) {
        let crate::network_tcp::testing::Event::Queued(packet) = event else {
            return;
        };
        // SAFETY: `packet.data` is initialized for `packet.size` bytes after `prepare_to_send`.
        let wire = unsafe { crate::services::ffi_slice(packet.data, packet.size) }.to_vec();
        SENT_CLIENT_PACKETS.with_borrow_mut(|sent| sent.push(wire));
    }

    /// Expected `PACKET_CLIENT_COMMAND` wire frame from pinned `OpenTTD` 15.3 (`SendCommand` +
    /// `EndianBuffer`): `[u16 size][u8 29][u8 company][u16 cmd][u16 err_msg][u16 len][args][u8 cb]`.
    /// Uses literal pinned 15.3 wire IDs so renumbering Rust enums fails the test.
    fn expected_client_command_frame(
        company: u8,
        pinned_cmd_id: u16,
        args: &[u8],
        callback: u8,
    ) -> Vec<u8> {
        const PACKET_CLIENT_COMMAND_15_3: u8 = 29;
        let mut body = Vec::with_capacity(9 + args.len());
        body.push(PACKET_CLIENT_COMMAND_15_3);
        body.push(company);
        body.extend_from_slice(&pinned_cmd_id.to_le_bytes());
        body.extend_from_slice(&0_u16.to_le_bytes());
        body.extend_from_slice(&u16::try_from(args.len()).unwrap().to_le_bytes());
        body.extend_from_slice(args);
        body.push(callback);
        let mut wire = Vec::with_capacity(2 + body.len());
        wire.extend_from_slice(&u16::try_from(2 + body.len()).unwrap().to_le_bytes());
        wire.extend_from_slice(&body);
        wire
    }

    fn check_client_command_wire(
        posting: &impl CommandPosting,
        cb: CommandCallback,
        pinned_cmd_id: u16,
        exp_args: &[u8],
        exp_cb: u8,
    ) {
        send_command(
            posting.cmd(),
            crate::table::strings::STR_NULL,
            cb,
            CompanyID::from_base(0),
            &posting.args(),
        );
        let sent = SENT_CLIENT_PACKETS.take();
        assert_eq!(
            sent,
            vec![expected_client_command_frame(
                0,
                pinned_cmd_id,
                exp_args,
                exp_cb
            )]
        );
    }

    /// Production client `Posting::new(cmd)` + `CommandPosting::args()` + `send_command`
    /// encodes exact `OpenTTD` 15.3 `PACKET_CLIENT_COMMAND` wire bytes for all five protocol
    /// commands, preserves valid callback `14`, and clears a mismatched callback to `0` with log.
    #[test]
    fn client_send_command_wire_bytes_match_original_for_all_five_commands_and_callback_fallback() {
        use crate::command::Posting;
        use crate::company_identity::CmdRenamePresident;
        use crate::landscape_cmd::CmdTerraformLand;
        use crate::road_cmd::CmdBuildRoadDepot;
        use crate::signs_cmd::CmdPlaceSign;
        use crate::slope_type::Slope;
        use crate::vehicle_transactions::clone::CmdCloneVehicle;

        crate::network::set_network_server(false);
        crate::network_client::testing::client(crate::network_client::ServerStatus::STATUS_ACTIVE);
        crate::network_tcp::testing::observe(record_client_packet);
        SENT_CLIENT_PACKETS.with_borrow_mut(Vec::clear);
        crate::debug::tests::take();

        let cb_other = CommandCallback::CcPlaySound_CONSTRUCTION_OTHER;
        assert_eq!(cb_other.0, 14);

        let rename = Posting::new(CmdRenamePresident {
            text: b"Protocol574_0",
        });
        // Pinned OpenTTD 15.3 `Commands` IDs from `src/command_type.h`:
        // 63=CMD_RENAME_PRESIDENT, 119=CMD_CLONE_VEHICLE, 67=CMD_PLACE_SIGN,
        // 10=CMD_TERRAFORM_LAND, 27=CMD_BUILD_ROAD_DEPOT.
        check_client_command_wire(&rename, cb_other, 63, b"Protocol574_0\0", 14);
        check_client_command_wire(
            &Posting::new(CmdCloneVehicle {
                tile: TileIndex::from_base(0x1234),
                veh_id: VehicleID::from_base(0x5678),
                share_orders: true,
            }),
            CommandCallback::NONE,
            119,
            &[0x34, 0x12, 0x00, 0x00, 0x78, 0x56, 0x00, 0x00, 0x01],
            0,
        );
        check_client_command_wire(
            &Posting::new(CmdPlaceSign {
                tile: TileIndex::from_base(0x0405),
                text: b"First574".as_slice(),
            }),
            CommandCallback::NONE,
            67,
            b"\x05\x04\x00\x00First574\0",
            0,
        );
        check_client_command_wire(
            &Posting::new(CmdTerraformLand {
                tile: TileIndex::from_base(0x0809),
                slope: Slope::SLOPE_N,
                dir_up: true,
            }),
            CommandCallback::NONE,
            10,
            &[0x09, 0x08, 0x00, 0x00, 0x08, 0x01],
            0,
        );
        check_client_command_wire(
            &Posting::new(CmdBuildRoadDepot {
                tile: TileIndex::from_base(0x0A0B),
                rt: RoadType::ROADTYPE_ROAD,
                dir: DiagDirection::DIAGDIR_NE,
            }),
            cb_other,
            27,
            &[0x0B, 0x0A, 0x00, 0x00, 0x00, 0x00],
            14,
        );
        // Mismatched callback (`CcPlaceSign` on `CMD_RENAME_PRESIDENT`) logs and sends 0.
        check_client_command_wire(
            &rename,
            CommandCallback::CcPlaceSign,
            63,
            b"Protocol574_0\0",
            0,
        );

        let logs = crate::debug::tests::take();
        assert!(logs.iter().any(|(cat, level, msg)| {
            cat == "net"
                && *level == 0
                && msg == b"Unknown callback for command; no callback sent (command: 63)"
        }));
    }

    /// `DistributeCommandPacket` keeps callback + `my_cmd` only for the owning client (or for
    /// server `EXECUTION` when `owner` is null) and skips clients before `STATUS_MAP`.
    #[test]
    #[expect(
        unsafe_code,
        reason = "inspects the test's own socket and execution queues"
    )]
    fn distribute_command_packet_filters_callbacks_by_owner() {
        crate::services_assert::isolate_test!(isolate_test_record);
        crate::network::set_network_server(true);
        crate::services_assert::bind_test_services(&crate::test_tables::SHARED, true);
        crate::window_func::testing::bind();
        for cs in server::iterate().collect::<Vec<_>>() {
            server::delete(cs);
        }
        free_local_command_queue();
        let next_frame = crate::network_frame::frame_counter_max().wrapping_add(1);

        let owner = server::testing::client(2);
        let other = server::testing::client(3);
        let pre_map = server::testing::client(4);
        server::set_status(owner, ClientStatus::STATUS_ACTIVE);
        server::set_status(other, ClientStatus::STATUS_ACTIVE);
        server::set_status(pre_map, ClientStatus::STATUS_AUTHORIZED);

        let mut client_cmd = CommandPacket {
            data: CommandData::from_vec(vec![0x0B, 0x0A, 0, 0, 0, 0]),
            callback: CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
            frame: 0,
            err_msg: StringID::from_base(0),
            company: CompanyID::from_base(0),
            cmd: Commands::CMD_BUILD_ROAD_DEPOT,
            my_cmd: false,
        };
        // SAFETY: All sockets are live in the pool and nothing borrows their queues.
        unsafe { distribute_command_packet(&raw mut client_cmd, owner.cast_const()) };

        // SAFETY: Reads the queues populated above.
        unsafe {
            let owner_q = &*server::outgoing(owner);
            let other_q = &*server::outgoing(other);
            let pre_map_q = &*server::outgoing(pre_map);
            let exec_q = &*EXECUTION.get();
            assert_eq!(owner_q.len(), 1);
            assert_eq!(
                (owner_q[0].callback, owner_q[0].my_cmd, owner_q[0].frame),
                (
                    CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
                    true,
                    next_frame
                )
            );
            assert_eq!(other_q.len(), 1);
            assert_eq!(
                (other_q[0].callback, other_q[0].my_cmd, other_q[0].frame),
                (CommandCallback::NONE, false, next_frame)
            );
            assert_eq!(pre_map_q.len(), 0);
            assert_eq!(exec_q.len(), 1);
            assert_eq!(
                (exec_q[0].callback, exec_q[0].my_cmd, exec_q[0].frame),
                (CommandCallback::NONE, false, next_frame)
            );
        }

        let mut server_cmd = CommandPacket {
            data: CommandData::from_vec(b"Server574\0".to_vec()),
            callback: CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
            frame: 0,
            err_msg: StringID::from_base(0),
            company: CompanyID::from_base(0),
            cmd: Commands::CMD_RENAME_PRESIDENT,
            my_cmd: false,
        };
        // SAFETY: As above.
        unsafe { distribute_command_packet(&raw mut server_cmd, std::ptr::null()) };

        // SAFETY: Reads the queues populated above.
        unsafe {
            let owner_q = &*server::outgoing(owner);
            let other_q = &*server::outgoing(other);
            let exec_q = &*EXECUTION.get();
            assert_eq!(owner_q.len(), 2);
            assert_eq!(
                (owner_q[1].callback, owner_q[1].my_cmd, owner_q[1].frame),
                (CommandCallback::NONE, false, next_frame)
            );
            assert_eq!(other_q.len(), 2);
            assert_eq!(
                (other_q[1].callback, other_q[1].my_cmd, other_q[1].frame),
                (CommandCallback::NONE, false, next_frame)
            );
            assert_eq!(exec_q.len(), 2);
            assert_eq!(
                (exec_q[1].callback, exec_q[1].my_cmd, exec_q[1].frame),
                (
                    CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
                    true,
                    next_frame
                )
            );
        }

        server::delete(owner);
        server::delete(other);
        server::delete(pre_map);
        free_local_command_queue();
    }

    #[derive(Debug, PartialEq, Eq)]
    struct ObservedCallback {
        callback: CommandCallback,
        cmd: Commands,
        succeeded: bool,
        cost: i64,
        tile: TileIndex,
    }

    thread_local! {
        static OBSERVED_CALLBACKS: std::cell::RefCell<Vec<ObservedCallback>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    pub(super) fn record_callback(callback: CommandCallback, reply: &Reply<'_>) {
        OBSERVED_CALLBACKS.with_borrow_mut(|recorded| {
            recorded.push(ObservedCallback {
                callback,
                cmd: reply.cmd,
                succeeded: reply.result.succeeded(),
                cost: reply.result.get_cost(),
                tile: reply.tile,
            });
        });
    }

    fn post_net_packet(cmd: Commands, data: Vec<u8>, callback: CommandCallback, my_cmd: bool) {
        crate::command::post_from_net(&CommandPacket {
            data: CommandData::from_vec(data),
            callback,
            frame: 0,
            err_msg: StringID::from_base(0),
            company: CompanyID::from_base(0),
            cmd,
            my_cmd,
        });
    }

    /// Executing a queued network command (`post_from_net` -> `internal_post` -> `callback.call`)
    /// dispatches a non-null callback unconditionally (even when `my_cmd == false`), dispatches
    /// nothing for `CommandCallback::NONE`, and delivers the real callback reply fields
    /// `(succeeded=true, cost=0, tile=0)` for `CMD_RENAME_PRESIDENT` and
    /// `(succeeded=true, cost=1_300, tile=place)` for `CMD_BUILD_ROAD_DEPOT`.
    #[test]
    #[expect(
        unsafe_code,
        reason = "configures the test's own company and command tables"
    )]
    fn post_from_net_dispatches_callbacks_independently_of_my_cmd_with_rename_and_depot_replies() {
        use crate::command::Posting;
        use crate::company_identity::CmdRenamePresident;
        use crate::landscape_cmd::fixture::Commands as FixtureCommands;
        use crate::road_cmd::CmdBuildRoadDepot;
        use crate::road_type::RoadTypes;
        use crate::sound_type::SoundFx;
        use crate::test_kit::{TestStations, leak};

        thread_local! {
            static CMD_TABLE: std::cell::Cell<Option<&'static crate::services::CommandServices>> =
                const { std::cell::Cell::new(None) };
        }
        extern "C" fn get_cmd() -> &'static crate::services::CommandServices {
            CMD_TABLE.get().unwrap()
        }

        crate::services_assert::isolate_test!(isolate_test_record);
        let stations = TestStations::new();
        let fixture = FixtureCommands::new((6, 6), &stations, |_| {});
        let company = crate::company::CompanyRef::get(CompanyID::from_base(0));
        company.set_avail_roadtypes(RoadTypes::from_element(RoadType::ROADTYPE_ROAD));
        // SAFETY: Fixture company record owned by this test.
        unsafe {
            (*company.finances()).money = 1_000_000;
        }
        CMD_TABLE.set(Some(fixture.command));
        crate::command_post::bind(leak(crate::command_post::Services {
            command: get_cmd,
            ..crate::test_tables::COMMAND_POST
        }));
        crate::services_assert::bind_test_services(fixture.shared, true);
        crate::news_func::testing::take();
        crate::language::testing::install_strings(&[
            crate::language::testing::numbers(crate::table::strings::STR_COMPANY_NAME, 1),
            crate::language::testing::numbers(crate::table::strings::STR_PRESIDENT_NAME, 1),
            crate::language::testing::numbers(crate::table::strings::STR_PRESIDENT_NAME_MANAGER, 1),
            crate::language::testing::numbers(crate::table::strings::STR_SV_UNNAMED, 0),
        ]);
        settings_client().sound.confirm.set(true);
        crate::company::set_price(crate::economy_type::Price::PR_BUILD_DEPOT_ROAD, 1_300);
        crate::sound::testing::listen(None);
        crate::sound::testing::heard();
        OBSERVED_CALLBACKS.with_borrow_mut(Vec::clear);

        let depot_place = TileIndex::from_base(16 * 64 + 16);
        let sound_other = u16::from(SoundFx::SND_1F_CONSTRUCTION_OTHER.to_underlying());
        let cb_other = CommandCallback::CcPlaySound_CONSTRUCTION_OTHER;

        // 1. Queued rename with `my_cmd == false` invokes callback with (succeeded, cost=0, tile=0).
        post_net_packet(
            Commands::CMD_RENAME_PRESIDENT,
            Posting::new(CmdRenamePresident { text: b"Net574_cb" }).args(),
            cb_other,
            false,
        );
        assert_eq!(crate::sound::testing::heard(), vec![sound_other]);
        assert_eq!(
            OBSERVED_CALLBACKS.take(),
            vec![ObservedCallback {
                callback: cb_other,
                cmd: Commands::CMD_RENAME_PRESIDENT,
                succeeded: true,
                cost: 0,
                tile: TileIndex::from_base(0),
            }]
        );

        // 2. Queued rename with `CommandCallback::NONE` and `my_cmd == true` invokes no callback.
        post_net_packet(
            Commands::CMD_RENAME_PRESIDENT,
            Posting::new(CmdRenamePresident {
                text: b"Net574_none",
            })
            .args(),
            CommandCallback::NONE,
            true,
        );
        assert_eq!(crate::sound::testing::heard(), Vec::<u16>::new());
        assert_eq!(OBSERVED_CALLBACKS.take(), Vec::<ObservedCallback>::new());

        // 3. Queued road depot invokes callback with (succeeded, cost=1_300, tile=depot_place).
        post_net_packet(
            Commands::CMD_BUILD_ROAD_DEPOT,
            Posting::new(CmdBuildRoadDepot {
                tile: depot_place,
                rt: RoadType::ROADTYPE_ROAD,
                dir: DiagDirection::DIAGDIR_NE,
            })
            .args(),
            cb_other,
            false,
        );
        assert_eq!(crate::sound::testing::heard(), vec![sound_other]);
        assert_eq!(
            OBSERVED_CALLBACKS.take(),
            vec![ObservedCallback {
                callback: cb_other,
                cmd: Commands::CMD_BUILD_ROAD_DEPOT,
                succeeded: true,
                cost: 1_300,
                tile: depot_place,
            }]
        );
    }
}
