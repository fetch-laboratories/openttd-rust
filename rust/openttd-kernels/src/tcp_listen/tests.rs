/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The listener over connections within this machine, for a class of sockets of the test.

use super::*;
use crate::debug::tests::take;
use crate::industrytype::NativeVec;
use crate::network_internal::NETWORK_BIND_LIST;
use std::cell::{Cell, RefCell};
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// The accepted clients, of which the class takes `room`.
#[derive(Default)]
struct Clients {
    room: usize,
    asked: Cell<usize>,
    accepted: RefCell<Vec<(*mut NetworkTCPSocketHandler, String)>>,
}
impl TCPListenHandler for Clients {
    type Client = *mut NetworkTCPSocketHandler;
    const FULL_PACKET: PacketType = 0;
    const BAN_PACKET: PacketType = 1;

    fn sockets() -> &'static GameState<SocketList> {
        static SOCKETS: GameState<SocketList> = GameState::new(SocketList::new());
        &SOCKETS
    }
    fn get_name() -> &'static str {
        "test"
    }
    fn allow_connection(&self) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.accepted.borrow().len() < self.room
    }
    fn accept_connection(&self, s: Socket, address: &NetworkAddress) {
        let address = address.clone().get_address_as_string(false);
        let client = crate::test_kit::leak_mut(NetworkTCPSocketHandler::new(s));
        // The pass that accepts it finds it neither writable nor readable.
        tcp::set_writable(client, true);
        let client = (&raw mut *client, String::from_utf8(address).unwrap());
        self.accepted.borrow_mut().push(client);
    }
    fn next(&self, cursor: &mut usize) -> Option<Self::Client> {
        let client = self.accepted.borrow().get(*cursor).map(|client| client.0);
        *cursor += 1;
        client
    }
    fn tcp(client: Self::Client) -> *mut NetworkTCPSocketHandler {
        client
    }
}

/// Listen on a free port of this machine, which another process could take only now.
fn listening_port() -> u16 {
    assert!(crate::network_core::network_core_initialize());
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .unwrap()
        .port();
    bind_to(b"127.0.0.1");
    assert!(listen::<Clients>(port));
    port
}
#[expect(unsafe_code, reason = "the bind list of the test's process")]
fn bind_to(address: &[u8]) {
    // SAFETY: The process runs one test, and nothing borrows the list.
    unsafe { *NETWORK_BIND_LIST.get() = NativeVec::from_vec(vec![list_entry(address)]) };
}
fn list_entry(address: &[u8]) -> NativeVec<u8> {
    NativeVec::from_vec(address.to_vec())
}
#[expect(unsafe_code, reason = "the ban list of the test's process")]
fn ban(entries: &[&[u8]]) {
    let entries = entries.iter().map(|entry| list_entry(entry)).collect();
    // SAFETY: As `bind_to`.
    unsafe { *NETWORK_BAN_LIST.get() = NativeVec::from_vec(entries) };
}
/// `n` connections that wait at the port.
fn connect<const N: usize>(port: u16) -> [TcpStream; N] {
    std::array::from_fn(|_| {
        let peer = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        peer
    })
}
/// One pass of the listener, which tells the clients that had something to read.
fn pass(clients: &Clients) -> Vec<*mut NetworkTCPSocketHandler> {
    let mut read = Vec::new();
    let okay = receive(clients, |client| {
        read.push(client);
        Ok::<_, Infallible>(())
    });
    assert_eq!(okay, Ok(true));
    read
}
/// Passes until the class was asked, or accepted, this often in all.
fn pass_until(done: impl Fn() -> bool, clients: &Clients) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "no client came");
        pass(clients);
    }
}
/// The lines since the last call, without the number of the frame.
fn lines() -> Vec<(i32, String)> {
    take()
        .into_iter()
        .map(|(_, level, line)| (level, String::from_utf8(line).unwrap()))
        .collect()
}
fn connected(peer: &TcpStream) -> (i32, String) {
    let address = peer.local_addr().unwrap().ip();
    (
        3,
        format!("[test] Client connected from {address} on frame 0"),
    )
}

/// How many connections can wait at one socket with the original's backlog of one: Windows refuses
/// the second, and Linux holds one more than it is told.
const WAITING: usize = if cfg!(windows) { 1 } else { 2 };

/// All connections that wait are accepted in one pass. It leaves them unwritable and unread, though
/// the last one has sent something; the next one reads that.
#[test]
fn a_pass_accepts_all_and_reads_them_only_in_the_next() {
    take();
    let port = listening_port();
    let mut peers = connect::<WAITING>(port);
    peers[WAITING - 1].write_all(&[1]).unwrap();
    let clients = Clients {
        room: WAITING,
        ..Clients::default()
    };
    lines();
    assert_eq!(pass(&clients), []);
    let accepted = clients.accepted.borrow().clone();
    let addresses = accepted.iter().map(|client| client.1.clone());
    let expected = peers
        .each_ref()
        .map(|peer| peer.local_addr().unwrap().to_string());
    assert_eq!(addresses.collect::<Vec<_>>(), expected);
    assert_eq!(lines(), peers.each_ref().map(connected));
    let writable = || std::array::from_fn(|n| tcp::writable(accepted[n].0));
    assert_eq!(writable(), [false; WAITING]);

    assert_eq!(pass(&clients), [accepted[WAITING - 1].0]);
    assert_eq!(writable(), [true; WAITING]);
    // An error ends the walk where it occurs.
    assert_eq!(receive(&clients, |_| Err::<(), _>("thrown")), Err("thrown"));

    close_listeners::<Clients>();
    assert_eq!(lines(), [(5, String::from("[test] Closed listeners"))]);
    TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).unwrap_err();
}

/// A full server and a ban each send their packet and end the connection. The first entry of the
/// ban list that holds the address decides, and before the server's room does.
#[test]
fn a_refused_client_is_told_why_and_let_go() {
    take();
    let port = listening_port();
    let clients = Clients::default();
    let answer = |peer: &mut TcpStream| {
        let mut read = Vec::new();
        peer.read_to_end(&mut read).unwrap();
        read
    };
    lines();

    let [mut peer] = connect(port);
    pass_until(|| clients.asked.get() == 1, &clients);
    assert_eq!(answer(&mut peer), [3, 0, 0]);
    assert_eq!(lines(), [connected(&peer)]);

    ban(&[b"192.0.2.1", b"127.0.0.0/8", b"127.0.0.1"]);
    let [mut peer] = connect(port);
    let connecting = std::thread::spawn(move || (answer(&mut peer), peer));
    pass_until(|| connecting.is_finished(), &clients);
    let (read, peer) = connecting.join().unwrap();
    assert_eq!(read, [3, 0, 1]);
    let banned = "[test] Banned ip tried to join (127.0.0.0/8), refused";
    assert_eq!(lines(), [connected(&peer), (2, String::from(banned))]);
    assert_eq!(
        (clients.asked.get(), clients.accepted.borrow().len()),
        (1, 0)
    );
    close_listeners::<Clients>();
}

/// An address that is not this machine's leaves the listener without a socket: it says so, and the
/// game goes back to the menu with an error.
#[test]
fn an_address_of_another_machine_is_an_error() {
    crate::language::testing::install_strings(&[crate::language::testing::numbers(
        STR_NETWORK_ERROR_SERVER_START,
        0,
    )]);
    crate::news_func::testing::take();
    assert!(crate::network_core::network_core_initialize());
    take();
    bind_to(b"192.0.2.1");
    assert!(!listen::<Clients>(3979));
    let lines = lines();
    let last = "Could not start network: could not create listening socket";
    assert_eq!(lines.last(), Some(&(0, String::from(last))));
    assert_eq!(
        crate::session::switch_mode(),
        crate::openttd::SwitchMode::SM_MENU
    );
    let shown = crate::news_func::testing::take();
    assert_eq!(shown.len(), 1, "{shown:?}");
}
