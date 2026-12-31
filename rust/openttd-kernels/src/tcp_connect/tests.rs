/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of what no scenario can show: the order of many addresses, the race with the resolver,
//! callbacks that change the list, the waits, and owners that go away in each phase.
//!
//! Every address is one of this machine. No test gives the resolver a name to look up.

use super::{
    Connecter, Frame, Session, Status, TCPConnecter, check_callbacks, create, kill_all,
    order_addresses, start_resolver, with,
};
use crate::address::{AddrInfo, AddrInfoEntry};
use crate::debug::tests::take;
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::{AF_INET, AF_INET6, AF_UNSPEC, SOCK_STREAM};
use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_int};
use std::io::Read;
use std::net::TcpListener;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(test)]
thread_local! {
    /// What the callbacks of a connecter were called with, by the connecter's number.
    static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// What the next failure callback does besides.
    static ON_FAILURE: Cell<fn()> = const { Cell::new(nothing) };
    /// What the next success callback does besides.
    static ON_CONNECT: Cell<fn()> = const { Cell::new(nothing) };
    /// The connecter another callback kills.
    static VICTIM: RefCell<Option<Rc<Connecter>>> = const { RefCell::new(None) };
    /// The socket of the last success.
    static CONNECTED: Cell<Socket> = const { Cell::new(Socket::INVALID_SOCKET) };
}

fn nothing() {}

fn events() -> Vec<String> {
    EVENTS.take()
}

/// The callbacks of the connecter of this number.
#[derive(Debug)]
struct Numbered(usize);

impl Numbered {
    fn event(&self, what: &str) {
        EVENTS.with_borrow_mut(|events| events.push(format!("{what} {}", self.0)));
    }
}

impl TCPConnecter for Numbered {
    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        self.event("connect");
        CONNECTED.set(s);
        ON_CONNECT.replace(nothing)();
        Ok(())
    }
    fn on_failure(&self) {
        self.event("failure");
        ON_FAILURE.replace(nothing)();
    }
}

impl Drop for Numbered {
    fn drop(&mut self) {
        self.event("destroy");
    }
}

fn setup() {
    assert!(crate::network_core::network_core_initialize());
    crate::services_assert::bind_test_services(&crate::test_tables::SHARED, true);
    take();
}

/// A connecter with callbacks of number `n`, which has not started.
fn numbered(n: usize, connection_string: &str) -> Rc<Connecter> {
    Rc::new(Connecter::new(
        connection_string.as_bytes().to_vec(),
        Box::new(Numbered(n)),
    ))
}

/// Put a connecter that has not started in the list, whose end calls `destroy`.
pub(crate) fn create_idle(destroy: fn()) {
    #[derive(Debug)]
    struct Idle(fn());
    impl TCPConnecter for Idle {
        fn on_connect(&self, _: &Session, _: *mut Frame, _: Socket) -> Result<(), ()> {
            Ok(())
        }
        fn on_failure(&self) {}
    }
    impl Drop for Idle {
        fn drop(&mut self) {
            (self.0)();
        }
    }
    create(Rc::new(Connecter::new(
        b"127.0.0.1:1".to_vec(),
        Box::new(Idle(destroy)),
    )));
}

/// The entry of a numeric address.
fn entry(host: &str, port: u16) -> AddrInfoEntry {
    let host = CString::new(host).expect("no NUL");
    let port = CString::new(port.to_string()).expect("no NUL");
    let ai = AddrInfo::lookup(Some(&host), &port, (AF_UNSPEC, SOCK_STREAM, 0))
        .expect("a numeric address");
    let entry = ai.iter().next().expect("an entry");
    AddrInfoEntry::new(entry)
}

/// A connecter whose resolver has ended with `addresses`.
fn resolved(n: usize, addresses: Vec<AddrInfoEntry>) -> Rc<Connecter> {
    let connecter = numbered(n, "127.0.0.1:1");
    connecter
        .resolution
        .addresses
        .set(addresses)
        .expect("not yet resolved");
    connecter.resolution.set_status(Status::CONNECTING);
    connecter
}

/// A connecter whose failure is to be reported.
fn failed(n: usize) -> Rc<Connecter> {
    let connecter = numbered(n, "127.0.0.1:1");
    connecter.resolution.set_status(Status::FAILURE);
    connecter
}

fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = listener.local_addr().expect("its address").port();
    (listener, port)
}

/// `f` until it holds, for at most ten seconds.
fn until(mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "it never holds");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// "Happy Eyeballs" needs an IPv6 address before the first IPv4 one, in the whole list. The filter
/// on the family applies after that.
#[test]
fn addresses_alternate_only_when_ipv6_comes_first() {
    setup();
    let v4: Vec<_> = (1..=3).map(|port| entry("127.0.0.1", port)).collect();
    let v6: Vec<_> = (4..=5).map(|port| entry("::1", port)).collect();
    let ports = |ai: &[AddrInfoEntry], family: c_int| -> Vec<u16> {
        order_addresses(ai.to_vec(), family)
            .iter()
            .map(|entry| entry.network_address().get_port())
            .collect()
    };
    let v4_first = [v4[0], v6[0], v4[1], v6[1]];
    assert_eq!(ports(&v4_first, AF_UNSPEC), [1, 4, 2, 5]);
    let v6_first = [v6[0], v6[1], v4[0], v4[1], v4[2]];
    assert_eq!(ports(&v6_first, AF_UNSPEC), [4, 1, 5, 2, 3]);
    // The dropped entries still decide, and one family keeps its order.
    assert_eq!(ports(&v4_first, AF_INET6), [4, 5]);
    assert_eq!(ports(&v6_first, AF_INET), [1, 2, 3]);
    assert_eq!(ports(&v4, AF_INET6), [] as [u16; 0]);
}

/// The resolver, run to its end before the game stores its own status.
fn resolver_ends_first(connecter: &Connecter) -> Option<JoinHandle<()>> {
    let thread = start_resolver(connecter)?;
    until(|| connecter.resolution.status() == Status::CONNECTING);
    Some(thread)
}

/// #1016, which the original has: the game's later store hides the resolver's, and the connecter
/// never tries an address.
#[test]
fn a_resolver_that_ends_before_the_games_store_is_never_seen() {
    setup();
    let connecter = numbered(1, "127.0.0.1:1");
    assert!(
        !connecter
            .check_connection(
                &crate::test_tables::SESSION,
                null_mut(),
                resolver_ends_first
            )
            .unwrap()
    );
    assert_eq!(connecter.resolution.status(), Status::RESOLVING);
    assert_eq!(connecter.resolution.addresses.get().map(Vec::len), Some(1));
    for _ in 0..3 {
        assert!(
            !connecter
                .check_activity(&crate::test_tables::SESSION, null_mut())
                .unwrap()
        );
    }
    assert_eq!(connecter.current_address.get(), 0);
    drop(connecter);
    assert_eq!(events(), ["destroy 1"]);
}

/// Without a thread the game resolves by itself, and tries the first address in the same check.
#[test]
fn a_connecter_without_a_thread_connects_in_the_same_check() {
    setup();
    let (listener, port) = listener();
    let connecter = numbered(1, &format!("127.0.0.1:{port}"));
    assert!(
        !connecter
            .check_connection(&crate::test_tables::SESSION, null_mut(), |_| None)
            .unwrap()
    );
    assert_eq!(connecter.current_address.get(), 1);
    until(|| {
        connecter
            .check_connection(&crate::test_tables::SESSION, null_mut(), |_| None)
            .unwrap()
    });
    listener.accept().expect("the connection");
    CONNECTED.get().close();

    drop(connecter);
    assert_eq!(events(), ["connect 1", "destroy 1"]);
}

/// Linux gives an empty name no address, unlike no name at all. Windows gives it its own.
#[cfg(unix)]
#[test]
fn an_empty_name_is_not_this_machine() {
    setup();
    let nameless = numbered(1, ":1");
    assert!(
        nameless
            .check_connection(&crate::test_tables::SESSION, null_mut(), |_| None)
            .unwrap()
    );
    assert_eq!(nameless.resolution.status(), Status::FAILURE);
    assert_eq!(events(), ["failure 1"]);
}

/// A failure callback that creates a connecter and kills the next one: the new one waits for the
/// next call, and the killed one ends without a callback.
#[test]
fn a_walk_skips_new_connecters_and_ends_killed_ones() {
    setup();
    let victim = failed(2);
    VICTIM.replace(Some(Rc::clone(&victim)));
    create(failed(1));
    create(victim);
    create(failed(3));
    ON_FAILURE.set(|| {
        create(failed(4));
        let victim = VICTIM.take().expect("a connecter to kill");
        victim.kill();
    });
    check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
    assert_eq!(
        events(),
        [
            "failure 1",
            "failure 3",
            "destroy 1",
            "destroy 2",
            "destroy 3"
        ]
    );
    check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
    assert_eq!(events(), ["failure 4", "destroy 4"]);
}

/// A callback that closes the network and connects anew ends the walk: neither the old connecters
/// nor the new ones get another call from it.
#[test]
fn a_walk_ends_when_a_callback_empties_the_list() {
    setup();
    for n in 1..=3 {
        create(failed(n));
    }
    ON_FAILURE.set(|| {
        kill_all();
        for n in 4..=6 {
            create(failed(n));
        }
    });
    check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
    // The one in its callback lives until the walk lets it go.
    assert_eq!(
        events(),
        ["failure 1", "destroy 2", "destroy 3", "destroy 1"]
    );
    assert_eq!(with(|c| c.connecters.len()), 3);
    kill_all();
    assert_eq!(events(), ["destroy 4", "destroy 5", "destroy 6"]);
}

/// 250 ms between two addresses, and 3 s after the last one.
#[test]
fn addresses_are_tried_250_ms_apart_and_given_up_after_3_s() {
    setup();
    let (_listener, port) = listener();
    let connecter = resolved(1, vec![entry("127.0.0.1", port); 2]);
    assert!(
        !connecter
            .check_connection(&crate::test_tables::SESSION, null_mut(), |_| None)
            .unwrap()
    );
    let start = connecter.last_attempt.get();
    let after = |ms| start + Duration::from_millis(ms);
    assert!(!connecter.no_socket_updates(after(249)));
    assert_eq!(connecter.current_address.get(), 1);
    assert!(!connecter.no_socket_updates(after(250)));
    assert_eq!(connecter.current_address.get(), 2);
    assert_eq!(connecter.sockets.borrow().len(), 2);

    connecter.last_attempt.set(start);
    assert!(!connecter.no_socket_updates(after(2_999)));
    assert_eq!(events(), Vec::<String>::new());
    assert!(connecter.no_socket_updates(after(3_000)));
    assert!(connecter.sockets.borrow().is_empty());
    assert_eq!(events(), ["failure 1"]);
}

/// Of two pending sockets the first in order of attempt is taken, and the other is closed.
#[test]
fn the_first_writable_socket_wins() {
    setup();
    let ((first, first_port), (second, second_port)) = (listener(), listener());
    let connecter = resolved(
        1,
        vec![
            entry("127.0.0.1", first_port),
            entry("127.0.0.1", second_port),
        ],
    );
    assert!(connecter.try_next_address() && connecter.try_next_address());
    let sockets: Vec<_> = connecter.sockets.borrow().iter().map(|s| s.0).collect();
    let (_first, _) = first.accept().expect("the first");
    let (mut second, _) = second.accept().expect("the second");
    until(|| {
        connecter
            .check_activity(&crate::test_tables::SESSION, null_mut())
            .unwrap()
    });
    assert_eq!(CONNECTED.get(), sockets[0]);
    assert_eq!(second.read(&mut [0]).expect("an end"), 0);
    sockets[0].close();
}

#[cfg(test)]
thread_local! {
    /// What lets the resolver of [`resolver_waits`] end.
    static GATE: RefCell<Option<Receiver<()>>> = const { RefCell::new(None) };
}

/// The resolver, behind the gate.
fn resolver_waits(connecter: &Connecter) -> JoinHandle<()> {
    let gate = GATE.take().expect("a gate");
    let resolution = std::sync::Arc::clone(&connecter.resolution);
    std::thread::spawn(move || {
        gate.recv().expect("the gate opens");
        resolution.resolve(b"127.0.0.1:1", AF_UNSPEC);
    })
}

/// The network closes while a name is resolved: the list's end waits for the resolver, which still
/// has all it uses, and the callbacks' object goes after it without a call.
#[test]
fn an_owner_that_goes_away_during_resolving_waits_for_the_resolver() {
    setup();
    let (open, gate) = channel();
    GATE.replace(Some(gate));
    let connecter = numbered(1, "127.0.0.1:1");
    assert!(
        !connecter
            .check_connection(&crate::test_tables::SESSION, null_mut(), |c| {
                Some(resolver_waits(c))
            })
            .unwrap()
    );
    let resolution = std::sync::Arc::clone(&connecter.resolution);
    // The owner of a handle kills it first, which waits for nothing.
    connecter.kill();
    assert_eq!(resolution.status(), Status::RESOLVING);
    create(connecter);
    let opener = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        open.send(()).expect("the resolver waits");
    });
    kill_all();
    assert_eq!(resolution.status(), Status::CONNECTING);
    assert_eq!(std::sync::Arc::strong_count(&resolution), 1);
    assert_eq!(events(), ["destroy 1"]);
    opener.join().expect("the opener ends");
}

/// An owner kills a connecter with a pending socket: the next walk closes the socket and calls
/// nothing, but a handle that the owner keeps holds both until it is given up.
#[test]
fn an_owner_that_goes_away_during_connecting_closes_its_sockets() {
    setup();
    let (listener, port) = listener();
    let handle = resolved(1, vec![entry("127.0.0.1", port)]);
    create(Rc::clone(&handle));
    check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
    let (mut peer, _) = listener.accept().expect("the connection");
    handle.kill();
    check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
    assert_eq!(events(), Vec::<String>::new());
    peer.set_nonblocking(true).expect("a mode");
    let open = peer.read(&mut [0]).expect_err("the socket is open");
    assert_eq!(open.kind(), std::io::ErrorKind::WouldBlock);

    drop(handle);
    peer.set_nonblocking(false).expect("a mode");
    assert_eq!(peer.read(&mut [0]).expect("an end"), 0);
    assert_eq!(events(), ["destroy 1"]);
}

/// The network closes in the callback of a success: the connecter ends after its callback, and the
/// socket stays with whoever was given it.
#[test]
fn an_owner_that_goes_away_at_success_keeps_the_socket_it_was_given() {
    setup();
    let (listener, port) = listener();
    create(resolved(1, vec![entry("127.0.0.1", port)]));
    ON_CONNECT.set(|| {
        kill_all();
        EVENTS.with_borrow_mut(|events| events.push(String::from("callback ends")));
    });
    until(|| {
        check_callbacks(&crate::test_tables::SESSION, null_mut()).unwrap();
        with(|c| c.connecters.is_empty())
    });
    assert_eq!(events(), ["connect 1", "callback ends", "destroy 1"]);
    let (mut peer, _) = listener.accept().expect("the connection");
    peer.set_nonblocking(true).expect("a mode");
    let open = peer.read(&mut [0]).expect_err("the socket is open");
    assert_eq!(open.kind(), std::io::ErrorKind::WouldBlock);
    CONNECTED.get().close();
}

/// The Game Coordinator's answer to an invite code arrives with the next check, also one it gives
/// while the connecter is made, as for a code that somebody waits for already. Until then the
/// connecter waits.
#[test]
fn an_invite_code_waits_for_the_game_coordinator() {
    setup();
    let server = |n| Connecter::new_server(b"+wanted", 1, Box::new(Numbered(n)));
    let (wanted, refused) = (server(1), server(2));
    let check = |connecter: &Rc<Connecter>| {
        connecter
            .check_activity(&crate::test_tables::SESSION, null_mut())
            .unwrap()
    };
    assert!(check(&refused));
    assert!(!check(&wanted));
    wanted.set_connected(Socket::numbered(7));
    assert!(check(&wanted));
    assert_eq!(CONNECTED.get(), Socket::numbered(7));
    assert_eq!(events(), ["failure 2", "connect 1"]);
}
