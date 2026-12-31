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
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::time::Duration;

/// How long the kernel may take to deliver to a socket of this machine, in milliseconds.
const DELIVERY_LIMIT: c_int = 30_000;

/// The bytes that may wait in a socket of the game. The game reads none while an order is carried
/// out, so more than the kernel takes for it would never arrive; it begins with twice this much.
const WAITING_LIMIT: c_int = 1 << 15;

/// What a line of the script has a peer do.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Listen on behalf of an address.
    Listen { name: String, port: u16 },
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

/// A connection that the game made.
struct Connection {
    name: String,
    /// The game's socket, until the game closes it.
    game: Option<c_int>,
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
            game: Some(game),
            peer: Some(peer),
            news: false,
        });
        Ok(&server.name)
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
        connection.game = None;
        Ok(&connection.name)
    }

    /// Carry out a line of the script. The error says why the script does not fit the game.
    pub fn carry_out(&mut self, order: Order) -> Result<(), String> {
        match order {
            Order::Listen { name, port } => {
                let listener =
                    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
                self.servers.push(Server {
                    name,
                    port,
                    listener,
                });
            }
            Order::Serve { name, bytes, idle } => {
                let connection = self.last_of(&name)?;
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
            .find(|connection| connection.game == Some(game))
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
            (Some(game), Some(peer)) => Ok((game, peer)),
            (None, _) => Err(format!(
                "the game has closed its connection to {}",
                self.name
            )),
            (_, None) => Err(format!("{} has hung up", self.name)),
        }
    }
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
    use std::os::fd::AsRawFd;

    use super::*;

    const ADDRESS: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 3979);

    fn listen(peers: &mut Peers) {
        let name = "server".to_owned();
        peers
            .carry_out(Order::Listen { name, port: 3979 })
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
        peers.carry_out(serve(&answer, false)).expect("sent");
        peers.carry_out(serve(&answer, true)).expect("sent");
        let mut found = [0; 10_001];
        assert_eq!(game.read(&mut found).expect("no wait"), 10_000);
        assert_eq!(found[..10_000], [7; 10_000]);
        // The end is there as soon as the peer hangs up.
        let name = "server".to_owned();
        peers.carry_out(Order::HangUp { name }).expect("closed");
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
                .carry_out(serve(&vec![7; limit - 1], true))
                .expect("sent");
            peers.carry_out(serve(b"!", true)).expect("sent");
            peers.carry_out(serve(b"?", true)).unwrap_err();
            assert_eq!(game.read(&mut found).expect("no wait"), limit);
            assert_eq!(found[limit - 1], b'!');
        }
    }

    #[test]
    fn a_script_that_the_game_does_not_follow_is_noticed() {
        let mut peers = Peers::default();
        listen(&mut peers);
        peers.carry_out(serve(b"", true)).unwrap_err();
        let game = connect(&mut peers);
        // A connection alone asks for nothing, and a question asks for one answer.
        peers.carry_out(serve(b"", false)).unwrap_err();
        (&game).write_all(b"?").expect("sent");
        peers.read(game.as_raw_fd(), 1).expect("a question");
        peers.carry_out(serve(b"", false)).expect("a question");
        peers.carry_out(serve(b"", false)).unwrap_err();
        assert_eq!(peers.closed(game.as_raw_fd()), Ok("server"));
        peers.carry_out(serve(b"late", true)).unwrap_err();
        // A second connection takes over the name.
        let other = connect(&mut peers);
        peers.carry_out(serve(b"answer", true)).expect("sent");
        drop((game, other));
    }
}
