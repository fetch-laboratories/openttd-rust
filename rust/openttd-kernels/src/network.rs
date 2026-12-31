/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network.h`: the flags that say what part this game has in a network. C++ reads and writes
//! them in place by their names, whose layout is that of `bool`. They are atomic, relaxed, because
//! some of the readers run beside the game loop, as the original's do.

use std::sync::atomic::{AtomicBool, Ordering};

/// `_networking`: are we in networking mode?
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_networking")]
static NETWORKING: AtomicBool = AtomicBool::new(false);

/// `_network_server`: network-server is active.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_server")]
static NETWORK_SERVER: AtomicBool = AtomicBool::new(false);

/// `_network_available`: is network mode available?
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_available")]
static NETWORK_AVAILABLE: AtomicBool = AtomicBool::new(false);

/// `_network_dedicated`: are we a dedicated server?
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_dedicated")]
static NETWORK_DEDICATED: AtomicBool = AtomicBool::new(false);

/// `_is_network_server`: does this client want to be a network-server?
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_is_network_server")]
static IS_NETWORK_SERVER: AtomicBool = AtomicBool::new(false);

/// `_networking`.
#[must_use]
pub fn networking() -> bool {
    NETWORKING.load(Ordering::Relaxed)
}

/// `_networking = value`.
pub(crate) fn set_networking(value: bool) {
    NETWORKING.store(value, Ordering::Relaxed);
}

/// `_network_server`.
#[must_use]
pub fn network_server() -> bool {
    NETWORK_SERVER.load(Ordering::Relaxed)
}

/// `_network_server = value`.
pub(crate) fn set_network_server(value: bool) {
    NETWORK_SERVER.store(value, Ordering::Relaxed);
}

/// `_network_available`.
pub(crate) fn network_available() -> bool {
    NETWORK_AVAILABLE.load(Ordering::Relaxed)
}

/// `_network_available = value`.
pub(crate) fn set_network_available(value: bool) {
    NETWORK_AVAILABLE.store(value, Ordering::Relaxed);
}

/// `_network_dedicated`.
pub(crate) fn network_dedicated() -> bool {
    NETWORK_DEDICATED.load(Ordering::Relaxed)
}

/// `_network_dedicated = value`.
pub(crate) fn set_network_dedicated(value: bool) {
    NETWORK_DEDICATED.store(value, Ordering::Relaxed);
}

/// `_is_network_server`.
pub(crate) fn is_network_server() -> bool {
    IS_NETWORK_SERVER.load(Ordering::Relaxed)
}

/// `_is_network_server = value`.
pub(crate) fn set_is_network_server(value: bool) {
    IS_NETWORK_SERVER.store(value, Ordering::Relaxed);
}
