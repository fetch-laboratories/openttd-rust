/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the game list, whose expected values follow `network_gamelist.cpp`.

use super::{
    NETWORK_GAME_LIST_VERSION, NetworkGameRef, items, network_game_list_add_item,
    network_game_list_remove_expired, network_game_list_remove_item,
};
use crate::window_func::testing;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};

/// The connection strings of the list, in its order.
#[expect(unsafe_code, reason = "the test's live items")]
fn listed() -> Vec<String> {
    items()
        .map(|item| {
            // SAFETY: A live item; the borrow ends with the copy.
            let text = unsafe { &(*item).connection_string }.as_slice().to_vec();
            String::from_utf8(text).unwrap()
        })
        .collect()
}

/// The servers that the Game Coordinator listed before the current version go, but for the ones
/// added by hand, whatever their version. The rest keep their order and their addresses.
#[test]
#[expect(unsafe_code, reason = "the statics of the test's process")]
fn remove_expired_keeps_the_current_version_and_the_manual_servers() {
    testing::bind();
    // SAFETY: The process runs one test.
    let set_version = |version| unsafe { *NETWORK_GAME_LIST_VERSION.get() = version };
    set_version(1);
    network_game_list_add_item(b"10.0.0.1:1");
    let manual = network_game_list_add_item(b"10.0.0.2:2");
    // SAFETY: A live item that nothing borrows.
    unsafe { (*manual).manually = true };
    let refreshed = network_game_list_add_item(b"10.0.0.3:3");
    set_version(2);
    // The Coordinator lists one server again and a new one.
    assert_eq!(network_game_list_add_item(b"10.0.0.3:3"), refreshed);
    // SAFETY: As above.
    unsafe { (*refreshed).version = 2 };
    let new = network_game_list_add_item(b"10.0.0.4");
    testing::take();

    network_game_list_remove_expired();
    assert_eq!(listed(), ["10.0.0.2:2", "10.0.0.3:3", "10.0.0.4:3979"]);
    assert_eq!(items().collect::<Vec<_>>(), [manual, refreshed, new]);

    // The window hears of it, also where nothing went.
    let told = [testing::Effect::InvalidateWindowData(
        WindowClass::WC_NETWORK_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_GAME),
        0,
        false,
    )];
    assert_eq!(testing::take(), told);
    network_game_list_remove_expired();
    assert_eq!(listed().len(), 3);
    assert_eq!(testing::take(), told);

    set_version(3);
    network_game_list_remove_expired();
    assert_eq!(listed(), ["10.0.0.2:2"]);
}

/// A window may name a server until its next paint, although the server has left the list by then. It
/// reads nothing of it, and the servers that stay keep their names.
#[test]
fn the_name_of_a_removed_server_reads_nothing() {
    testing::bind();
    let add = |address| NetworkGameRef::new(network_game_list_add_item(address)).unwrap();
    let address = |server: NetworkGameRef| server.with(|item| item.connection_string.len());
    let removed = add(b"10.0.0.1:1");
    let kept = add(b"10.0.0.20:2");
    assert_eq!((address(removed), address(kept)), (Some(10), Some(11)));
    assert!(removed.grfconfig().is_some());

    network_game_list_remove_item(removed);
    assert_eq!((address(removed), address(kept)), (None, Some(11)));
    assert!(removed.grfconfig().is_none());
    assert_eq!(NetworkGameRef::iterate().collect::<Vec<_>>(), [kept]);

    // It is gone, so there is nothing to tell a window.
    testing::take();
    network_game_list_remove_item(removed);
    assert_eq!(testing::take(), []);
}
