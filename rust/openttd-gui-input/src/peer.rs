/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The servers that a script plays to the game, over sockets on loopback.
//!
//! They live on the game's own thread. The kernel may deliver what one socket sends a moment
//! later, so every function here ends only once the other end holds it: the peer reads the bytes
//! that the game sent, by their number, and an order returns when the game's own socket has all
//! the bytes or the end. What a round of the game finds then follows from the script alone.

use std::ffi::{c_int, c_short, c_uint, c_void};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::Duration;

/// How long the kernel may take to deliver to a socket of this machine, in milliseconds.
const DELIVERY_LIMIT: c_int = 30_000;

/// The bytes that may wait in a socket of the game. The game reads none while an order is carried
/// out, so more than the kernel takes for it would never arrive; it begins with twice this much.
const WAITING_LIMIT: c_int = 1 << 15;

/// Set while the library binds a listener of its own, so its `listen` hook lets it pass without
/// touching the session lock or replacing the game's listening socket.
static OWN_BIND: AtomicBool = AtomicBool::new(false);

struct OwnBind;

impl OwnBind {
    fn enter() -> Self {
        OWN_BIND.store(true, Relaxed);
        Self
    }
}

impl Drop for OwnBind {
    fn drop(&mut self) {
        OWN_BIND.store(false, Relaxed);
    }
}

/// Whether a `listen` call comes from the library's own `TcpListener::bind`.
fn own_bind() -> bool {
    OWN_BIND.load(Relaxed)
}

/// Bind a loopback listener for a scripted server while marking the bind as the library's own so
/// [`Listener::observe_listen`] ignores it.
fn bind_script_listener(mut after_listen: impl FnMut(c_int)) -> Result<TcpListener, String> {
    let _guard = OwnBind::enter();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    after_listen(listener.as_raw_fd());
    Ok(listener)
}

/// Single authoritative owner of the game's listening socket descriptor (`-1` while closed).
///
/// Interposers inspect and update it before acquiring `SESSION`, and `Session::poll` passes its
/// current descriptor to `Peers::carry_out`.
pub struct Listener(AtomicI32);

impl Listener {
    pub const fn new() -> Self {
        Self(AtomicI32::new(-1))
    }

    /// Record the game's listening socket after a successful `listen`, ignoring the library's own
    /// binds and non-IPv4 sockets.
    pub fn observe_listen(&self, socket: c_int, result: c_int) {
        if result == 0 && !own_bind() && local_port(socket).is_ok() {
            self.0.store(socket, Relaxed);
        }
    }

    /// Whether `socket` is the game's current listening socket.
    pub fn is(&self, socket: c_int) -> bool {
        socket >= 0 && self.0.load(Relaxed) == socket
    }

    /// Forget the game's listening socket when the game closes it.
    pub fn clear(&self, socket: c_int) {
        if socket >= 0 {
            let _ = self.0.compare_exchange(socket, -1, Relaxed, Relaxed);
        }
    }

    /// The game's current listening socket, if any.
    pub fn get(&self) -> Option<c_int> {
        let socket = self.0.load(Relaxed);
        (socket >= 0).then_some(socket)
    }
}

/// What a line of the script has a peer do.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Listen on behalf of an address.
    Listen { name: String, port: u16 },
    /// Connect to the game's listening socket.
    Join { name: String },
    /// Send bytes on the last connection. Unless `idle`, something must have arrived.
    Serve {
        name: String,
        bytes: Vec<u8>,
        idle: bool,
    },
    /// Close the last connection.
    HangUp { name: String },
}

/// A listener, which stands for `127.0.0.1:port`.
struct Server {
    name: String,
    port: u16,
    listener: TcpListener,
}

/// The game's end of a connection with a peer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// A peer connected to the game's listener from this local address; the game has not accepted it.
    Waiting(SocketAddrV4),
    /// The game's socket, until the game closes it.
    Open(c_int),
    /// The game has closed its socket.
    Closed,
}

/// A connection between the game and a peer.
struct Connection {
    name: String,
    game: End,
    /// The other end, until a peer hangs up.
    peer: Option<TcpStream>,
    /// Whether the game sent something since the last answer.
    news: bool,
}

/// The servers of a script with their connections, in the order in which they began.
#[derive(Default)]
pub struct Peers {
    servers: Vec<Server>,
    connections: Vec<Connection>,
    /// Count of scripted joins so each receives a distinct deterministic loopback source IP.
    joins: u16,
}

impl Peers {
    /// Where the listener that stands for an address is, or `None`, for the game to be refused.
    pub fn place(&self, address: SocketAddrV4) -> Option<SocketAddrV4> {
        let server = self
            .servers
            .iter()
            .find(|server| address.ip() == &Ipv4Addr::LOCALHOST && address.port() == server.port)?;
        let port = server.listener.local_addr().ok()?.port();
        Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
    }

    /// Take the connection that a socket of the game has just begun to the listener for an
    /// address, and wait until the game's end is connected too. It returns the server's name.
    pub fn accept(&mut self, game: c_int, port: u16) -> Result<&str, String> {
        let server = self
            .servers
            .iter()
            .find(|server| server.port == port)
            .ok_or_else(|| format!("nothing listens for port {port}"))?;
        let (peer, _) = server.listener.accept().map_err(|e| e.to_string())?;
        wait_for(game, POLLOUT)?;
        peer.set_write_timeout(Some(Duration::from_millis(
            DELIVERY_LIMIT.unsigned_abs().into(),
        )))
        .map_err(|e| e.to_string())?;
        self.connections.push(Connection {
            name: server.name.clone(),
            game: End::Open(game),
            peer: Some(peer),
            news: false,
        });
        Ok(&server.name)
    }

    /// The game accepted a peer that joined its listening socket from `peer`.
    pub fn joined(&mut self, game: c_int, peer: SocketAddrV4) -> Result<&str, String> {
        let connection = self
            .connections
            .iter_mut()
            .find(|connection| connection.game == End::Waiting(peer))
            .ok_or_else(|| format!("no peer joined from {peer}"))?;
        connection.game = End::Open(game);
        Ok(&connection.name)
    }

    fn next_join_ip(&mut self) -> Ipv4Addr {
        let index = self.joins;
        self.joins = self.joins.wrapping_add(1);
        let third = u8::try_from((index / 253) % 256).unwrap_or(0);
        let fourth = u8::try_from(index % 253 + 2).unwrap_or(2);
        Ipv4Addr::new(127, 0, third, fourth)
    }

    /// Read what the game sent on a socket, with the name of the server that got it. A peer that
    /// has hung up reads nothing.
    pub fn read(&mut self, game: c_int, count: usize) -> Result<(&str, Vec<u8>), String> {
        let connection = self.of_game(game)?;
        connection.news = true;
        let mut bytes = Vec::new();
        if let Some(peer) = &mut connection.peer {
            bytes.resize(count, 0);
            peer.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        }
        Ok((&connection.name, bytes))
    }

    /// The game closes a socket. It returns the name of the server.
    pub fn closed(&mut self, game: c_int) -> Result<&str, String> {
        let connection = self.of_game(game)?;
        connection.game = End::Closed;
        Ok(&connection.name)
    }

    /// Carry out a line of the script. The error says why the script does not fit the game.
    pub fn carry_out(&mut self, order: Order, listener: Option<c_int>) -> Result<(), String> {
        match order {
            Order::Listen { name, port } => {
                let listener = bind_script_listener(|_| {})?;
                self.servers.push(Server {
                    name,
                    port,
                    listener,
                });
            }
            Order::Join { name } => {
                let listener = listener.ok_or_else(|| "the game is not listening".to_owned())?;
                let port = local_port(listener)?;
                let source = self.next_join_ip();
                let peer = connect_loopback(port, source)?;
                let SocketAddr::V4(peer_addr) = peer.local_addr().map_err(|e| e.to_string())?
                else {
                    return Err("joined socket is not IPv4".to_owned());
                };
                wait_for(listener, POLLIN)?;
                self.connections.push(Connection {
                    name,
                    game: End::Waiting(peer_addr),
                    peer: Some(peer),
                    news: false,
                });
            }
            Order::Serve { name, bytes, idle } => {
                let connection = self.last_of(&name)?;
                if matches!(connection.game, End::Waiting(_)) {
                    return Err(format!("the game has not accepted {name}"));
                }
                if !std::mem::take(&mut connection.news) && !idle {
                    return Err(format!("nothing arrived at {name}"));
                }
                if !bytes.is_empty() {
                    let (game, peer) = connection.ends()?;
                    deliver(peer, game, &bytes)?;
                }
            }
            Order::HangUp { name } => {
                let connection = self.last_of(&name)?;
                let (game, _) = connection.ends()?;
                connection.peer = None;
                wait_for(game, POLLRDHUP)?;
            }
        }
        Ok(())
    }

    fn of_game(&mut self, game: c_int) -> Result<&mut Connection, String> {
        self.connections
            .iter_mut()
            .find(|connection| connection.game == End::Open(game))
            .ok_or_else(|| format!("socket {game} is no connection of the game"))
    }

    fn last_of(&mut self, name: &str) -> Result<&mut Connection, String> {
        self.connections
            .iter_mut()
            .rfind(|connection| connection.name == name)
            .ok_or_else(|| format!("the game has not connected to {name}"))
    }
}

impl Connection {
    /// Both ends, which an order needs to be open.
    fn ends(&mut self) -> Result<(c_int, &mut TcpStream), String> {
        match (self.game, &mut self.peer) {
            (End::Open(game), Some(peer)) => Ok((game, peer)),
            (End::Waiting(_), _) => Err(format!("the game has not accepted {}", self.name)),
            (End::Closed, _) => Err(format!(
                "the game has closed its connection to {}",
                self.name
            )),
            (_, None) => Err(format!("{} has hung up", self.name)),
        }
    }
}

/// The IPv4 address of a socket's local (`peer == false`) or remote (`peer == true`) end.
#[expect(unsafe_code, reason = "calls the C library's socket address query")]
fn socket_addr(socket: c_int, peer: bool) -> Result<SocketAddrV4, String> {
    unsafe extern "C" {
        fn getsockname(socket: c_int, address: *mut u8, length: *mut c_uint) -> c_int;
        fn getpeername(socket: c_int, address: *mut u8, length: *mut c_uint) -> c_int;
    }
    let mut address = [0_u8; 128];
    let mut length = 128_u32;
    // SAFETY: `address` holds 128 bytes (`sockaddr_storage`) and `length` gives that capacity.
    let result = unsafe {
        if peer {
            getpeername(socket, address.as_mut_ptr(), &raw mut length)
        } else {
            getsockname(socket, address.as_mut_ptr(), &raw mut length)
        }
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if length < 16 || u16::from_ne_bytes([address[0], address[1]]) != crate::AF_INET {
        return Err("socket is not IPv4".to_owned());
    }
    let port = u16::from_be_bytes([address[2], address[3]]);
    let ip = Ipv4Addr::new(address[4], address[5], address[6], address[7]);
    Ok(SocketAddrV4::new(ip, port))
}

/// The IPv4 port that `socket` is bound to locally.
fn local_port(socket: c_int) -> Result<u16, String> {
    socket_addr(socket, false).map(|addr| addr.port())
}

/// The IPv4 address of the remote end connected to `socket`.
pub fn peer_addr(socket: c_int) -> Result<SocketAddrV4, String> {
    socket_addr(socket, true)
}

/// Connect a TCP socket from `source` to `127.0.0.1:port` through the C library's `connect`,
/// bypassing this library's own `connect` hook.
#[expect(
    unsafe_code,
    reason = "calls the C library's socket, bind, and connect"
)]
fn connect_loopback(port: u16, source: Ipv4Addr) -> Result<TcpStream, String> {
    const SOCK_STREAM: c_int = 1;
    const SOCK_CLOEXEC: c_int = 0x80000;
    type Connect = extern "C" fn(c_int, *const u8, c_uint) -> c_int;
    unsafe extern "C" {
        fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
        fn bind(socket: c_int, address: *const u8, length: c_uint) -> c_int;
    }
    // SAFETY: Standard POSIX socket creation for an IPv4 TCP stream.
    let raw = unsafe { socket(c_int::from(crate::AF_INET), SOCK_STREAM | SOCK_CLOEXEC, 0) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // SAFETY: `raw` is a fresh owned file descriptor returned by `socket`.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let local = crate::encode_ipv4(SocketAddrV4::new(source, 0));
    // SAFETY: `local` is a valid 16-byte Linux `sockaddr_in`.
    if unsafe { bind(fd.as_raw_fd(), local.as_ptr(), 16) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // SAFETY: The C library declares `connect` with this signature.
    let real =
        unsafe { std::mem::transmute::<*mut c_void, Connect>(crate::next_symbol(c"connect")?) };
    let target = crate::encode_ipv4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    if real(fd.as_raw_fd(), target.as_ptr(), 16) != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let peer = TcpStream::from(fd);
    peer.set_write_timeout(Some(Duration::from_millis(
        DELIVERY_LIMIT.unsigned_abs().into(),
    )))
    .map_err(|e| e.to_string())?;
    Ok(peer)
}

const POLLIN: c_short = 1;
const POLLOUT: c_short = 4;
const POLLRDHUP: c_short = 0x2000;

/// A `struct pollfd`.
#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

/// Wait until the kernel reports something of a socket.
#[expect(unsafe_code, reason = "calls the C library's function")]
fn wait_for(socket: c_int, events: c_short) -> Result<(), String> {
    unsafe extern "C" {
        fn poll(places: *mut PollFd, count: u64, timeout: c_int) -> c_int;
    }
    let mut place = PollFd {
        fd: socket,
        events,
        revents: 0,
    };
    // SAFETY: The count is that of the places.
    let found = unsafe { poll(&raw mut place, 1, DELIVERY_LIMIT) };
    if found == 1 && place.revents & events != 0 {
        return Ok(());
    }
    Err(format!(
        "socket {socket} reports {:#x} and not {events:#x}",
        place.revents
    ))
}

/// Have the kernel report a socket as readable only when it holds this many bytes.
#[expect(unsafe_code, reason = "calls the C library's function")]
fn readable_from(socket: c_int, count: c_int) -> Result<(), String> {
    const SOL_SOCKET: c_int = 1;
    const SO_RCVLOWAT: c_int = 18;
    unsafe extern "C" {
        fn setsockopt(
            socket: c_int,
            level: c_int,
            name: c_int,
            value: *const c_void,
            size: c_uint,
        ) -> c_int;
    }
    // SAFETY: The option is an int, whose size this passes.
    let result = unsafe {
        setsockopt(
            socket,
            SOL_SOCKET,
            SO_RCVLOWAT,
            (&raw const count).cast(),
            4,
        )
    };
    (result == 0)
        .then_some(())
        .ok_or_else(|| std::io::Error::last_os_error().to_string())
}

/// The bytes that a socket holds unread.
#[expect(unsafe_code, reason = "calls the C library's function")]
fn unread(socket: c_int) -> Result<c_int, String> {
    const FIONREAD: u64 = 0x541B;
    unsafe extern "C" {
        fn ioctl(file: c_int, request: u64, ...) -> c_int;
    }
    let mut count: c_int = 0;
    // SAFETY: This request writes one int.
    let result = unsafe { ioctl(socket, FIONREAD, &raw mut count) };
    (result == 0)
        .then_some(count)
        .ok_or_else(|| std::io::Error::last_os_error().to_string())
}

/// Send bytes and wait until the game's socket holds all of them.
fn deliver(peer: &mut TcpStream, game: c_int, bytes: &[u8]) -> Result<(), String> {
    let count = c_int::try_from(bytes.len()).map_err(|e| e.to_string())?;
    let waiting = unread(game)?.saturating_add(count);
    if waiting > WAITING_LIMIT {
        return Err(format!(
            "{waiting} bytes would wait for the game, which takes {WAITING_LIMIT}: serve them in \
             several rounds"
        ));
    }
    readable_from(game, waiting)?;
    peer.write_all(bytes).map_err(|e| e.to_string())?;
    wait_for(game, POLLIN)?;
    readable_from(game, 1)?;
    let found = unread(game)?;
    (found == waiting)
        .then_some(())
        .ok_or_else(|| format!("the game's socket holds {found} of {waiting} bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 3979);

    fn listen(peers: &mut Peers) {
        let name = "server".to_owned();
        peers
            .carry_out(Order::Listen { name, port: 3979 }, None)
            .expect("a listener");
    }

    fn serve(bytes: &[u8], idle: bool) -> Order {
        Order::Serve {
            name: "server".to_owned(),
            bytes: bytes.to_vec(),
            idle,
        }
    }

    /// What the game does to connect.
    fn connect(peers: &mut Peers) -> TcpStream {
        let place = peers.place(ADDRESS).expect("a listener");
        let game = TcpStream::connect(place).expect("a connection");
        assert_eq!(peers.accept(game.as_raw_fd(), 3979), Ok("server"));
        game.set_nonblocking(true)
            .expect("a socket that never waits");
        game
    }

    #[test]
    fn an_address_without_a_listener_is_refused() {
        let mut peers = Peers::default();
        assert_eq!(peers.place(ADDRESS), None);
        listen(&mut peers);
        assert!(peers.place(ADDRESS).is_some());
        for other in ["127.0.0.1:3978", "127.0.0.2:3979", "192.0.2.1:3979"] {
            assert_eq!(peers.place(other.parse().expect("an address")), None);
        }
    }

    #[test]
    fn the_game_finds_an_answer_whole_and_at_once() {
        let mut peers = Peers::default();
        listen(&mut peers);
        let mut game = connect(&mut peers);
        game.write_all(b"question").expect("sent");
        let read = peers.read(game.as_raw_fd(), 8);
        assert_eq!(read, Ok(("server", b"question".to_vec())));
        // Two answers, of which the game has read nothing when the second comes.
        let answer = [7; 5000];
        peers.carry_out(serve(&answer, false), None).expect("sent");
        peers.carry_out(serve(&answer, true), None).expect("sent");
        let mut found = [0; 10_001];
        assert_eq!(game.read(&mut found).expect("no wait"), 10_000);
        assert_eq!(found[..10_000], [7; 10_000]);
        // The end is there as soon as the peer hangs up.
        let name = "server".to_owned();
        peers
            .carry_out(Order::HangUp { name }, None)
            .expect("closed");
        assert_eq!(game.read(&mut found).expect("no wait"), 0);
    }

    #[test]
    fn a_peer_sends_no_more_than_the_game_can_hold() {
        let mut peers = Peers::default();
        listen(&mut peers);
        let mut game = connect(&mut peers);
        let limit = usize::try_from(WAITING_LIMIT).expect("a size");
        let mut found = vec![0; limit + 1];
        for _ in 0..3 {
            peers
                .carry_out(serve(&vec![7; limit - 1], true), None)
                .expect("sent");
            peers.carry_out(serve(b"!", true), None).expect("sent");
            peers.carry_out(serve(b"?", true), None).unwrap_err();
            assert_eq!(game.read(&mut found).expect("no wait"), limit);
            assert_eq!(found[limit - 1], b'!');
        }
    }

    #[test]
    fn a_script_that_the_game_does_not_follow_is_noticed() {
        let mut peers = Peers::default();
        listen(&mut peers);
        peers.carry_out(serve(b"", true), None).unwrap_err();
        let game = connect(&mut peers);
        // A connection alone asks for nothing, and a question asks for one answer.
        peers.carry_out(serve(b"", false), None).unwrap_err();
        (&game).write_all(b"?").expect("sent");
        peers.read(game.as_raw_fd(), 1).expect("a question");
        peers
            .carry_out(serve(b"", false), None)
            .expect("a question");
        peers.carry_out(serve(b"", false), None).unwrap_err();
        assert_eq!(peers.closed(game.as_raw_fd()), Ok("server"));
        peers.carry_out(serve(b"late", true), None).unwrap_err();
        // A second connection takes over the name.
        let other = connect(&mut peers);
        peers.carry_out(serve(b"answer", true), None).expect("sent");
        drop((game, other));
    }

    #[test]
    fn a_player_joins_the_game_listener_beside_a_script_listener() {
        let mut peers = Peers::default();
        let listener = Listener::new();

        // A script bind passes through the shared `observe_listen` branch and is ignored.
        let early_script = bind_script_listener(|fd| listener.observe_listen(fd, 0))
            .expect("early script listener");
        assert_eq!(listener.get(), None);
        drop(early_script);
        peers
            .carry_out(
                Order::Join {
                    name: "guest".to_owned(),
                },
                listener.get(),
            )
            .unwrap_err();

        // Now the game listens, and a later script bind leaves the game listener untouched.
        let game_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("game listener");
        listener.observe_listen(game_listener.as_raw_fd(), 0);
        assert!(listener.is(game_listener.as_raw_fd()));
        let late_script = bind_script_listener(|fd| listener.observe_listen(fd, 0))
            .expect("late script listener");
        assert!(listener.is(game_listener.as_raw_fd()));
        assert!(!listener.is(late_script.as_raw_fd()));
        drop(late_script);

        // A player connects to the game's listener; serving before accept is refused.
        peers
            .carry_out(
                Order::Join {
                    name: "guest".to_owned(),
                },
                listener.get(),
            )
            .expect("joined");
        for idle in [false, true] {
            peers
                .carry_out(
                    Order::Serve {
                        name: "guest".to_owned(),
                        bytes: b"hi".to_vec(),
                        idle,
                    },
                    listener.get(),
                )
                .unwrap_err();
            peers
                .carry_out(
                    Order::Serve {
                        name: "guest".to_owned(),
                        bytes: Vec::new(),
                        idle,
                    },
                    listener.get(),
                )
                .unwrap_err();
        }

        // Once the game accepts, both directions deliver bytes.
        let (mut game, _) = game_listener.accept().expect("accepted");
        let first_addr = peer_addr(game.as_raw_fd()).expect("peer addr");
        assert_eq!(*first_addr.ip(), Ipv4Addr::new(127, 0, 0, 2));
        assert_eq!(peers.joined(game.as_raw_fd(), first_addr), Ok("guest"));
        game.set_nonblocking(true)
            .expect("a socket that never waits");
        peers
            .carry_out(
                Order::Serve {
                    name: "guest".to_owned(),
                    bytes: b"hello".to_vec(),
                    idle: true,
                },
                listener.get(),
            )
            .expect("sent");
        let mut received = [0; 16];
        assert_eq!(game.read(&mut received).expect("no wait"), 5);
        assert_eq!(&received[..5], b"hello");

        game.write_all(b"welcome").expect("reply");
        assert_eq!(
            peers.read(game.as_raw_fd(), 7),
            Ok(("guest", b"welcome".to_vec()))
        );
        peers
            .carry_out(
                Order::Serve {
                    name: "guest".to_owned(),
                    bytes: b"ok".to_vec(),
                    idle: false,
                },
                listener.get(),
            )
            .expect("reply after news");
        assert_eq!(game.read(&mut received).expect("no wait"), 2);
        assert_eq!(&received[..2], b"ok");

        // A second joined player gets a distinct deterministic loopback source IP.
        peers
            .carry_out(
                Order::Join {
                    name: "other".to_owned(),
                },
                listener.get(),
            )
            .expect("second joined");
        let (other_game, _) = game_listener.accept().expect("second accepted");
        let second_addr = peer_addr(other_game.as_raw_fd()).expect("second peer addr");
        assert_eq!(*second_addr.ip(), Ipv4Addr::new(127, 0, 0, 3));
        assert_ne!(first_addr.ip(), second_addr.ip());
        assert_eq!(
            peers.joined(other_game.as_raw_fd(), second_addr),
            Ok("other")
        );

        // Closing the game listener stops further joins.
        listener.clear(game_listener.as_raw_fd());
        drop(game_listener);
        peers
            .carry_out(
                Order::Join {
                    name: "late".to_owned(),
                },
                listener.get(),
            )
            .unwrap_err();
    }
}
