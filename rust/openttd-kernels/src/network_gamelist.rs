/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_gamelist.cpp`: this file handles the `GameList`. Also, it handles the request to
//! a server for data about the server.
//!
//! Safety contract: the game-state mutex serializes every access to the list and its items, which
//! C++ reads in place. The list owns its items, and an item keeps its address until it leaves the
//! list, as the Game Coordinator's client holds it. The server list window holds items by
//! [`NetworkGameRef`], and reads none that may have left the list. A window that is told of
//! a change removes no item. Each `SAFETY` line below cites this contract.

use crate::address::ServerAddress;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::network_config::NETWORK_DEFAULT_PORT;
use crate::network_game_info::NetworkGameInfo;
use crate::network_internal::{network_rebuild_host_list, update_network_game_window};
use crate::newgrf_config::{self, FindGRFConfigMode, GRFConfigFlag, GRFConfigList, GRFStatus};
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::timer_game_calendar::CalendarDate;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;

/// `NetworkGameStatus`: the status a server can be in.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkGameStatus(u8);

impl NetworkGameStatus {
    /// Server is offline (or cannot be queried).
    pub const NGLS_OFFLINE: Self = Self(0);
    /// Server is online.
    pub const NGLS_ONLINE: Self = Self(1);
    /// Server is full and cannot be queried.
    pub const NGLS_FULL: Self = Self(2);
    /// You are banned from this server.
    pub const NGLS_BANNED: Self = Self(3);
    /// Server is too old to query.
    pub const NGLS_TOO_OLD: Self = Self(4);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `NetworkGame`: structure with information shown in the game list (GUI).
    "NetworkGame" ["network_gamelist"] => pub struct NetworkGame {
        /// The game information of this server.
        pub info: NetworkGameInfo => "NetworkGameInfo",
        /// Address of the server.
        pub connection_string: NativeVec<u8> => "RustText",
        /// Stats of the server.
        pub status: NetworkGameStatus => "NetworkGameStatus",
        /// True if the server was added manually.
        pub manually: bool,
        /// Whether this server is being queried.
        pub refreshing: bool,
        /// Used to see which servers are no longer available on the Game Coordinator and can be removed.
        pub version: i32,
    }
}

record_accessors! {
    item: NetworkGame => item;
    set manually, set_manually: bool;
    both refreshing, set_refreshing: bool;
    set status, set_status: NetworkGameStatus;
    set version, set_version: i32;
}

/// `_network_game_list`: game list of this client. A fixture reads it in place
/// (`network-game-fixture.hpp`).
#[expect(unsafe_code, reason = "a static that a fixture reaches by its symbol")]
#[unsafe(export_name = "_network_game_list")]
static NETWORK_GAME_LIST: GameState<NativeVec<*mut NetworkGame>> = GameState::new(NativeVec::new());
/// `_network_game_list_version`: current version of all items in the list.
static NETWORK_GAME_LIST_VERSION: GameState<i32> = GameState::new(0);

/// `_network_game_list_version`.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
pub(crate) fn network_game_list_version() -> i32 {
    // SAFETY: The module's contract; one load.
    unsafe { *NETWORK_GAME_LIST_VERSION.get() }
}

/// `_network_game_list_version++`.
#[expect(unsafe_code, reason = "a store of a process-wide static")]
pub(crate) fn increment_network_game_list_version() {
    // SAFETY: The module's contract; one store.
    unsafe { *NETWORK_GAME_LIST_VERSION.get() += 1 };
}

/// `NetworkGame *`: a server of the list, read in place.
///
/// A window may keep one after the server has left the list; it compares its address then, as the original does, and reads the
/// one that [`listed`](Self::listed) or a new list gives. It cannot tell an item from a later one at the same
/// address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkGameRef(*mut NetworkGame);

impl NetworkGameRef {
    /// Each server of `_network_game_list`.
    pub fn iterate() -> impl Iterator<Item = Self> {
        items().map(Self)
    }

    /// The server at this address as the list has it, or `None` if there is none. Read that one: this
    /// one may point to an item that has been freed, even where the list has a later item at the same
    /// address.
    #[must_use]
    pub fn listed(self) -> Option<Self> {
        Self::iterate().find(|&server| server == self)
    }

    /// A server that has just been added, or `None` for null.
    pub(crate) fn new(item: *mut NetworkGame) -> Option<Self> {
        (!item.is_null()).then_some(Self(item))
    }

    /// The item, for C++.
    pub(crate) const fn as_ptr(self) -> *mut NetworkGame {
        self.0
    }

    record_accessors! {
        self => self.0;
        /// Stats of the server.
        @public get status: NetworkGameStatus;
        /// Whether this server is being queried.
        @public get refreshing: bool;
    }

    record_accessors! {
        self => self.0, info;
        /// When the game started.
        @public get calendar_start: CalendarDate;
        /// Current calendar date.
        @public get calendar_date: CalendarDate;
        /// Amount of ticks the game has been running unpaused.
        @public get ticks_playing: u64;
        /// Map width.
        @public get map_width: u16;
        /// Map height.
        @public get map_height: u16;
        /// Is this server passworded?
        @public get use_password: bool;
        /// Current count of clients on server.
        @public get clients_on: u8;
        /// Max clients allowed on server.
        @public get clients_max: u8;
        /// How many started companies do we have.
        @public get companies_on: u8;
        /// Max companies allowed on server.
        @public get companies_max: u8;
        /// The used landscape.
        @public get landscape: LandscapeType;
        /// Version of the gamescript.
        @public get gamescript_version: i32;
        /// Can we connect to this server or not? (based on `server_revision`)
        @public get version_compatible: bool;
        /// Can we connect to this server or not? (based on `server_revision` _and_ `grf_match`)
        @public get compatible: bool;
    }
}

/// The texts of a server, each until it is assigned or the server leaves the list.
#[expect(unsafe_code, reason = "the address and length of a live server's text")]
impl NetworkGameRef {
    /// Address of the server.
    #[must_use]
    pub fn connection_string(self) -> ByteSpan {
        // SAFETY: The module's contract: a live item; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).connection_string.as_slice() })
    }

    /// Server name.
    #[must_use]
    pub fn server_name(self) -> ByteSpan {
        // SAFETY: As above.
        ByteSpan::of(unsafe { (*self.0).info.server_name.as_slice() })
    }

    /// The version number the server is using.
    #[must_use]
    pub fn server_revision(self) -> ByteSpan {
        // SAFETY: As above.
        ByteSpan::of(unsafe { (*self.0).info.server_revision.as_slice() })
    }

    /// Name of the gamescript.
    #[must_use]
    pub fn gamescript_name(self) -> ByteSpan {
        // SAFETY: As above.
        ByteSpan::of(unsafe { (*self.0).info.gamescript_name.as_slice() })
    }

    /// List of `NewGRF` files used. A window of `NewGRF`s copies it at once.
    #[must_use]
    pub fn grfconfig(self) -> *mut GRFConfigList {
        // SAFETY: As above; an address, and no borrow.
        unsafe { &raw mut (*self.0).info.grfconfig }
    }

    /// Whether the server uses a `NewGRF`: `!grfconfig.empty()`.
    #[must_use]
    pub fn has_newgrfs(self) -> bool {
        newgrf_config::list_len(self.grfconfig()) != 0
    }
}

/// The item at `index`, or null behind the last.
#[expect(unsafe_code, reason = "reads the process-wide list")]
pub(crate) fn item_at(index: usize) -> *mut NetworkGame {
    // SAFETY: The module's contract; the borrow ends with the statement.
    let item = unsafe { (*NETWORK_GAME_LIST.get()).as_slice().get(index).copied() };
    item.unwrap_or(std::ptr::null_mut())
}

/// Each item of the list, taken by its index before the loop body runs.
pub(crate) fn items() -> impl Iterator<Item = *mut NetworkGame> {
    (0..).map(item_at).take_while(|item| !item.is_null())
}

/// `NetworkGameListAddItem`: add a new item to the linked gamelist. If the IP and Port match
/// return the existing item instead of adding it again. `connection_string` is the address of the
/// to-be added item.
#[expect(unsafe_code, reason = "reads and grows the process-wide list")]
pub(crate) fn network_game_list_add_item(connection_string: &[u8]) -> *mut NetworkGame {
    /* Parse the connection string to ensure the default port is there. */
    let resolved_connection_string =
        ServerAddress::parse(connection_string, NETWORK_DEFAULT_PORT, None).connection_string;

    /* Check if it's already added. */
    // SAFETY: The module's contract; the borrow ends with the comparison.
    let matches = |item: &*mut NetworkGame| unsafe {
        (**item).connection_string.as_slice() == resolved_connection_string
    };
    if let Some(item) = items().find(matches) {
        return item;
    }

    let mut info = NetworkGameInfo::new();
    info.gamescript_version = -1;
    let item = Box::into_raw(Box::new(NetworkGame {
        info,
        connection_string: NativeVec::from_vec(resolved_connection_string),
        status: NetworkGameStatus::NGLS_OFFLINE,
        manually: false,
        refreshing: false,
        version: network_game_list_version(),
    }));
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (*NETWORK_GAME_LIST.get()).push(item) };

    update_network_game_window();

    item
}

/// Take the items that `remove` picks out of the list and free them; whether there was one.
#[expect(
    unsafe_code,
    reason = "shrinks the process-wide list and frees its items"
)]
fn remove_items(remove: impl Fn(*mut NetworkGame) -> bool) -> bool {
    // SAFETY: The module's contract; the borrow ends with the statement. `remove` only reads the
    // item it is given, and the end of an item reaches neither the list nor a window.
    unsafe {
        (*NETWORK_GAME_LIST.get()).edit(|list| {
            let len = list.len();
            list.retain(|&item| {
                let removed = remove(item);
                if removed {
                    // `network_game_list_add_item` made the item, and the list gives it up.
                    drop(Box::from_raw(item));
                }
                !removed
            });
            list.len() != len
        })
    }
}

/// `NetworkGameListRemoveItem`: remove an item from the gamelist linked list.
pub fn network_game_list_remove_item(remove: NetworkGameRef) {
    let NetworkGameRef(remove) = remove;
    if remove_items(|item| std::ptr::eq(item, remove)) {
        network_rebuild_host_list();
        update_network_game_window();
    }
}

/// `NetworkGameListRemoveExpired`: remove all servers that have not recently been updated. Call
/// this after you received all the servers from the Game Coordinator, so the ones that are no
/// longer listed are removed.
#[expect(unsafe_code, reason = "reads the process-wide list's items")]
pub(crate) fn network_game_list_remove_expired() {
    // SAFETY: The module's contract; field-sized loads.
    remove_items(|item| unsafe {
        !(*item).manually && (*item).version < network_game_list_version()
    });

    update_network_game_window();
}

/// `NetworkAfterNewGRFScan`: rebuild the `GRFConfig`'s of the servers in the game list as we did a
/// rescan and might have found new `NewGRFs`.
#[expect(unsafe_code, reason = "writes the process-wide list's items")]
pub(crate) fn network_after_newgrf_scan() {
    for item in items() {
        // SAFETY: The module's contract: nothing below reaches the item but through this borrow.
        let info = unsafe { &mut (*item).info };
        /* Reset compatibility state */
        info.compatible = info.version_compatible;

        for &mut c in &mut info.grfconfig {
            // SAFETY: The list's elements are live configs, and none is one of `_all_grfs`.
            let c = unsafe { &mut *c };
            native_assert!(c.flags.test(GRFConfigFlag::Copy));

            let f = newgrf_config::find_grf_config(
                c.ident.grfid,
                FindGRFConfigMode::FGCM_EXACT,
                Some(&c.ident.md5sum),
                0,
            );
            // SAFETY: A found config is a live one of `_all_grfs`, which nothing here changes.
            if let Some(f) = unsafe { f.as_ref() } {
                c.filename.clone_from(&f.filename);
                c.name.assign(&f.name);
                c.info.assign(&f.info);
                c.status = GRFStatus::GCS_UNKNOWN;
            } else {
                /* Don't know the GRF (anymore), so mark game incompatible. */
                c.status = GRFStatus::GCS_NOT_FOUND;

                /* If we miss a file, we're obviously incompatible. */
                info.compatible = false;
            }
        }
    }

    invalidate_window_classes_data(WindowClass::WC_NETWORK_WINDOW, 0, false);
}

/// `NetworkGameListRemoveItem` for the fixture.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_game_list_remove_item(remove: *const NetworkGame) {
    network_game_list_remove_item(NetworkGameRef(remove.cast_mut()));
}

#[cfg(test)]
mod tests;
