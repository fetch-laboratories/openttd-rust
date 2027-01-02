/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_query.cpp`: query part of the network protocol.
//!
//! Safety contract: the game-state mutex serializes every access. [`QUERIES`] owns the pending
//! queries, one allocation each, so a query keeps its address; [`send_receive`] ends one and
//! [`shutdown`] the rest, and nothing else holds one. No borrow of the list lasts over a call. An
//! item of the game list is live from its lookup on, as nothing below removes one. Each `SAFETY`
//! line below cites this contract, or that of `network_socket.rs`.

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::misc::steady_clock_nanoseconds;
use crate::network_frame::{Services, packet_new, packet_send};
use crate::network_game_info::{check_game_compatibility, deserialize_network_game_info};
use crate::network_gamelist::{
    NetworkGame, NetworkGameStatus, network_game_list_add_item, refreshing, set_refreshing,
    set_status,
};
use crate::network_internal::update_network_game_window;
use crate::network_socket::{self as socket, GameSocket, role};
use crate::network_tcp as tcp;
use crate::network_type::{NetworkErrorCode, NetworkRecvStatus};
use crate::newgrf_config::clear_grf_config_list;
use crate::os_abstraction::Socket;
use crate::packet::{self, State};
use crate::services_assert::native_assert;
use crate::session::{Frame, Services as Session};
use crate::tcp_game::PacketGameType;

/// `QueryNetworkGameSocketHandler`: class for handling the client side of querying a game server.
#[repr(C)]
pub(crate) struct QueryNetworkGameSocketHandler {
    /// The base `NetworkGameSocketHandler`, which comes first.
    game: GameSocket,
    /// Address we are connected to.
    connection_string: Vec<u8>,
}

impl Drop for QueryNetworkGameSocketHandler {
    /// The member goes first, and then those of the base class.
    fn drop(&mut self) {
        self.connection_string = Vec::new();
        self.game.incoming = Vec::new();
    }
}

/// `queries`: pending queries.
static QUERIES: GameState<Vec<*mut QueryNetworkGameSocketHandler>> = GameState::new(Vec::new());

/// The query at `index`, if there is one.
#[expect(unsafe_code, reason = "borrows the process-wide list")]
fn query_at(index: usize) -> Option<*mut GameSocket> {
    // SAFETY: The module's contract; the borrow ends with the statement.
    let query = unsafe { (&*QUERIES.get()).get(index).copied() };
    query.map(<*mut _>::cast)
}

/// `queries.erase(it)`.
#[expect(unsafe_code, reason = "shrinks the process-wide list")]
fn erase(index: usize) {
    // SAFETY: The module's contract; the borrow ends with the removal, and the list owned the box.
    unsafe {
        let query = (&mut *QUERIES.get()).remove(index);
        drop(Box::from_raw(query));
    }
}

/// `NetworkGameListAddItem(this->connection_string)`.
#[expect(unsafe_code, reason = "borrows a field of the live record")]
fn game_list_item(game: *mut GameSocket) -> *mut NetworkGame {
    let query = game.cast::<QueryNetworkGameSocketHandler>();
    // SAFETY: The module's contract; the borrow ends with the call, which ends no query.
    network_game_list_add_item(unsafe { &(*query).connection_string })
}

/// `QueryServer`: start to query a server based on an open socket.
/// - `s`: the socket to connect with.
/// - `connection_string`: the connection string of the server.
#[expect(unsafe_code, reason = "grows the process-wide list")]
pub(crate) fn query_server(s: Socket, connection_string: &[u8]) {
    let query = Box::into_raw(Box::new(QueryNetworkGameSocketHandler {
        game: GameSocket::new(s, role::QUERY),
        connection_string: connection_string.to_vec(),
    }));
    send_game_info(query.cast());

    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (&mut *QUERIES.get()).push(query) };
}

/// `CloseConnection`.
pub(crate) fn close_connection(
    game: *mut GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    native_assert!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    native_assert!(tcp::is_connected(socket::tcp(game)));

    /* Connection is closed, but we never received a packet. Must be offline. */
    let item = game_list_item(game);
    if refreshing(item) {
        set_status(item, NetworkGameStatus::NGLS_OFFLINE);
        set_refreshing(item, false);

        update_network_game_window();
    }

    status
}

/// `CheckConnection`: check the connection's state, i.e. is the connection still up?
#[expect(unsafe_code, reason = "borrows a field of the live record")]
fn check_connection(game: *mut GameSocket) -> bool {
    /// `std::chrono::seconds(5)` in `steady_clock` nanoseconds.
    const FIVE_SECONDS: i64 = 5_000_000_000;

    let lag = steady_clock_nanoseconds().wrapping_sub(socket::last_packet(game));

    /* If there was no response in 5 seconds, terminate the query. */
    if lag > FIVE_SECONDS {
        let query = game.cast::<QueryNetworkGameSocketHandler>();
        debug!(
            net,
            0,
            "Timeout while waiting for response from {}",
            // SAFETY: The module's contract; the borrow ends with the line.
            Bytes(unsafe { &(*query).connection_string })
        );
        close_connection(game, NetworkRecvStatus::NETWORK_RECV_STATUS_CONNECTION_LOST);
        return false;
    }

    true
}

/// `Receive`: check whether we received/can send some data from/to the server and when that's the
/// case handle it appropriately. True when everything went okay. `Err` is a recorded exception.
fn receive(
    session: &Session,
    s: &Services,
    game: *mut GameSocket,
    frame: *mut Frame,
) -> Result<bool, ()> {
    if tcp::can_send_receive(socket::tcp(game)) {
        let res = crate::network_dispatch::receive_packets(session, s, game, frame)?;
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            close_connection(game, res);
            return Ok(false);
        }
    }
    Ok(true)
}

/// `SendGameInfo`: query the server for server information.
fn send_game_info(game: *mut GameSocket) {
    debug!(net, 9, "Query::SendGameInfo()");

    packet_send(
        game,
        packet_new(game, PacketGameType::PACKET_CLIENT_GAME_INFO),
    );
}

/// What each answer of a server ends with: the item has its new status, and the query is over.
fn answered(item: *mut NetworkGame, status: NetworkGameStatus) -> NetworkRecvStatus {
    set_status(item, status);
    set_refreshing(item, false);

    update_network_game_window();

    NetworkRecvStatus::NETWORK_RECV_STATUS_CLOSE_QUERY
}

/// `Receive_SERVER_FULL`.
pub(crate) fn receive_server_full(game: *mut GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_FULL()");

    answered(game_list_item(game), NetworkGameStatus::NGLS_FULL)
}

/// `Receive_SERVER_BANNED`.
pub(crate) fn receive_server_banned(game: *mut GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_BANNED()");

    answered(game_list_item(game), NetworkGameStatus::NGLS_BANNED)
}

/// `Receive_SERVER_GAME_INFO`.
///
/// # Safety
/// `game` is a live query and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet into the live item")]
pub(crate) unsafe fn receive_server_game_info(
    s: &Services,
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_GAME_INFO()");

    let item = game_list_item(game);

    // SAFETY: The module's contract; no reference is formed.
    let info = unsafe { &raw mut (*item).info };
    // SAFETY: As above, and this function's contract for the packet.
    unsafe {
        /* Clear any existing GRFConfig chain. */
        clear_grf_config_list(&raw mut (*info).grfconfig);
        /* Retrieve the NetworkGameInfo from the packet. */
        deserialize_network_game_info(p, info, None);
        /* Check for compatibility with the client. */
        check_game_compatibility(s.command.company.shared, info);
    }
    /* Ensure we consider the server online. */
    answered(item, NetworkGameStatus::NGLS_ONLINE)
}

/// `Receive_SERVER_ERROR`.
///
/// # Safety
/// `game` is a live query and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_error(
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    // SAFETY: This function's contract.
    let error = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9,
        "Query::Receive_SERVER_ERROR(): error={}",
        error.to_underlying()
    );

    let status = if error == NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED {
        /* If we query a server that is 1.11.1 or older, we get an
         * NETWORK_ERROR_NOT_EXPECTED on requesting the game info. Show to the
         * user this server is too old to query.
         */
        NetworkGameStatus::NGLS_TOO_OLD
    } else {
        NetworkGameStatus::NGLS_OFFLINE
    };
    answered(game_list_item(game), status)
}

/// `SendReceive`: check if any query needs to send or receive. `Err` is a recorded exception.
pub(crate) fn send_receive(session: &Session, s: &Services, frame: *mut Frame) -> Result<(), ()> {
    let mut index = 0;
    while let Some(query) = query_at(index) {
        if !receive(session, s, query, frame)? || !check_connection(query) {
            erase(index);
        } else {
            index += 1;
        }
    }

    for query in (0..).map_while(query_at) {
        socket::send(s, query);
    }
    Ok(())
}

/// The destruction of `queries` at exit: each query that still waits closes its connection.
#[expect(unsafe_code, reason = "empties the process-wide list")]
pub(crate) fn shutdown() {
    // SAFETY: The module's contract; the borrow ends with the exchange, and the list owned the
    // boxes.
    unsafe {
        for query in std::mem::take(&mut *QUERIES.get()) {
            drop(Box::from_raw(query));
        }
    }
}

/// A query for the tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::{GameSocket, Socket, query_at, query_server};

    /// A query of `connection_string` over this connection, the only one.
    pub(crate) fn query(s: Socket, connection_string: &[u8]) -> *mut GameSocket {
        super::shutdown();
        query_server(s, connection_string);
        query_at(0).expect("the new query")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industrytype::NativeVec;
    use crate::network_config::NETWORK_GAME_INFO_VERSION;
    use crate::network_gamelist::{
        NetworkGameRef, items, network_after_newgrf_scan, network_game_list_remove_item,
    };
    use crate::network_internal::{
        network_add_server, network_host_list, network_query_server, network_rebuild_host_list,
    };
    use crate::newgrf_config::{self, GRFConfig, GRFIdentifier, GRFStatus};
    use crate::rev::RevisionVariables;
    use crate::services::ByteSpan;
    use crate::services_assert::isolate_test;
    use crate::test_kit::leak;
    use crate::test_tables as tt;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    const REVISION: &[u8] = b"20261227-fixture-g14ec60f248";
    const GRF_ID: u32 = u32::from_le_bytes(*b"OR\x13\x94");
    const LATER_ID: u32 = u32::from_le_bytes(*b"OR\x13\x95");
    const KNOWN_MD5: [u8; 16] = [0xAA; 16];
    const LATER_MD5: [u8; 16] = [0xBB; 16];

    fn wire_packet(kind: PacketGameType, payload: &[u8]) -> Vec<u8> {
        let len = u16::try_from(payload.len() + 3).unwrap();
        let mut out = Vec::with_capacity(usize::from(len));
        out.extend_from_slice(&len.to_le_bytes());
        out.push(kind.to_underlying());
        out.extend_from_slice(payload);
        out
    }

    fn game_info_payload(name: &[u8]) -> Vec<u8> {
        let mut out = vec![NETWORK_GAME_INFO_VERSION];
        out.extend_from_slice(&42_u64.to_le_bytes());
        out.push(1); // NST_GRFID_MD5_NAME
        out.extend_from_slice(&(-1_i32).to_le_bytes());
        out.push(0); // empty script name
        out.push(2); // 2 GRFs
        for (grfid, md5, grf_name) in [
            (GRF_ID, KNOWN_MD5, &b"Installed"[..]),
            (LATER_ID, LATER_MD5, &b"Later"[..]),
        ] {
            out.extend_from_slice(&grfid.to_le_bytes());
            out.extend_from_slice(&md5);
            out.extend_from_slice(grf_name);
            out.push(0);
        }
        out.extend_from_slice(&730_000_u32.to_le_bytes());
        out.extend_from_slice(&712_000_u32.to_le_bytes());
        out.extend_from_slice(&[9, 3, 77]);
        out.extend_from_slice(name);
        out.push(0);
        out.extend_from_slice(REVISION);
        out.push(0);
        out.extend_from_slice(&[0, 25, 1, 0]);
        out.extend_from_slice(&256_u16.to_le_bytes());
        out.extend_from_slice(&256_u16.to_le_bytes());
        out.extend_from_slice(&[0, 1]);
        out
    }

    fn spawn_responder(reply: Vec<u8>, hold_open: bool) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("query listener");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut hdr = [0u8; 3];
                if stream.read_exact(&mut hdr).is_err() {
                    continue;
                }
                if !reply.is_empty() {
                    let _ = stream.write_all(&reply);
                    let _ = stream.flush();
                }
                if hold_open {
                    let _ = stream.read(&mut [0u8; 1]);
                }
            }
        });
        port
    }

    static RESOLVE_GATE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

    fn wait_loop_end(name: &'static str) {
        if name == "ottd:resolve" {
            let (lock, cvar) = &RESOLVE_GATE;
            let guard = lock.lock().unwrap();
            let entered = *guard;
            let _ = cvar.wait_timeout_while(guard, Duration::from_secs(2), |n| *n <= entered);
        }
    }

    fn bump_loop() {
        let (lock, cvar) = &RESOLVE_GATE;
        *lock.lock().unwrap() += 1;
        cvar.notify_all();
    }

    extern "C" fn fixture_revision() -> *const RevisionVariables {
        leak(RevisionVariables {
            build_date: ByteSpan::EMPTY,
            content_version: ByteSpan::EMPTY,
            newgrf_version: 0,
            revision: ByteSpan::of(REVISION),
            revision_hash: ByteSpan::of(b"14ec60f248547d4d062a1160f0fc26d742319888"),
            revision_modified: 0,
            revision_year: ByteSpan::EMPTY,
            revision_tagged: 0,
        })
    }

    extern "C" fn not_failed(_: *mut Frame) -> bool {
        false
    }

    fn make_grf(grfid: u32, md5: [u8; 16], file: &[u8], name: &[u8]) -> *mut GRFConfig {
        let mut c = GRFConfig::new(NativeVec::from_vec(file.to_vec()));
        c.ident = GRFIdentifier { grfid, md5sum: md5 };
        crate::newgrf_text::add_default_grf_text_to_wrapper(&mut c.name, name);
        newgrf_config::new_config(c)
    }

    #[expect(
        unsafe_code,
        reason = "reads live items of the isolated test's game list"
    )]
    fn find_item(addr: &str) -> *mut NetworkGame {
        items()
            .find(|&it| {
                // SAFETY: Live item of the isolated game list; borrow ends with comparison.
                unsafe { (*it).connection_string.as_slice() == addr.as_bytes() }
            })
            .expect("item in game list")
    }

    #[expect(
        unsafe_code,
        reason = "reads live items of the isolated test's game list"
    )]
    fn wait_query(
        session: &Session,
        frame_services: &Services,
        addr: &str,
        age_silent: bool,
    ) -> NetworkGameStatus {
        let item = find_item(addr);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut aged = false;
        while refreshing(item) || crate::network_coordinator::connecting() {
            assert!(Instant::now() < deadline, "query timed out for {addr}");
            assert!(crate::tcp_connect::check_callbacks(session, std::ptr::null_mut()).is_ok());
            bump_loop();
            assert!(send_receive(session, frame_services, std::ptr::null_mut()).is_ok());
            crate::network_coordinator::send_receive();
            if age_silent
                && !aged
                && let Some(q) = query_at(0)
            {
                // Age below the 5-second limit first and verify the query stays pending.
                socket::set_last_packet(q, steady_clock_nanoseconds() - 4_000_000_000);
                assert!(send_receive(session, frame_services, std::ptr::null_mut()).is_ok());
                assert!(
                    query_at(0).is_some() && refreshing(item),
                    "silent query must stay pending below the 5-second timeout"
                );
                // Now age past the 5-second limit so the next pump times it out.
                socket::set_last_packet(q, steady_clock_nanoseconds() - 6_000_000_000);
                aged = true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        // SAFETY: Live item of the isolated game list.
        unsafe { (*item).status }
    }

    #[expect(
        unsafe_code,
        reason = "reads live items of the isolated test's game list"
    )]
    fn assert_host_list_and_rescan(
        session: &Session,
        frame_services: &Services,
        all: *mut newgrf_config::GRFConfigList,
    ) {
        let added_port = spawn_responder(
            wire_packet(
                PacketGameType::PACKET_SERVER_GAME_INFO,
                &game_info_payload(b"Added730"),
            ),
            false,
        );
        let removed_port = spawn_responder(
            wire_packet(
                PacketGameType::PACKET_SERVER_GAME_INFO,
                &game_info_payload(b"Removed730"),
            ),
            false,
        );
        assert!(network_add_server(b"", true, false).is_none());
        let added_addr = format!("127.0.0.1:{added_port}");
        let removed_addr = format!("127.0.0.1:{removed_port}");
        assert!(network_add_server(added_addr.as_bytes(), false, false).is_some());
        assert_eq!(
            wait_query(session, frame_services, &added_addr, false),
            NetworkGameStatus::NGLS_ONLINE
        );
        let added_ref = network_add_server(added_addr.as_bytes(), true, true).unwrap();
        let added_item = find_item(&added_addr);
        // SAFETY: Live item of the isolated game list.
        unsafe {
            assert!((*added_item).manually);
            assert_eq!((*added_item).version, i32::MAX);
        }
        let removed_ref = network_add_server(removed_addr.as_bytes(), true, false).unwrap();
        assert_eq!(
            wait_query(session, frame_services, &removed_addr, false),
            NetworkGameStatus::NGLS_ONLINE
        );

        network_rebuild_host_list();
        assert_eq!(
            network_host_list(),
            vec![
                added_addr.as_bytes().to_vec(),
                removed_addr.as_bytes().to_vec()
            ]
        );
        network_game_list_remove_item(removed_ref);
        assert_eq!(network_host_list(), vec![added_addr.as_bytes().to_vec()]);
        let _: Option<NetworkGameRef> = added_ref.listed();
        assert_eq!(added_ref.listed(), Some(added_ref));
        assert_eq!(removed_ref.listed(), None);

        // Before rescan: GRF_ID installed, LATER_ID missing -> incompatible.
        // SAFETY: Live item of the isolated game list.
        unsafe {
            let info = &(*added_item).info;
            assert_eq!((info.version_compatible, info.compatible), (true, false));
            assert_eq!((*info.grfconfig[0]).status, GRFStatus::GCS_UNKNOWN);
            assert_eq!((*info.grfconfig[1]).status, GRFStatus::GCS_NOT_FOUND);
        }

        // Swap `_all_grfs` to LATER_ID only, then add GRF_ID back -> compatible.
        newgrf_config::clear_grf_config_list(all);
        newgrf_config::insert_grf_config(
            all,
            0,
            make_grf(LATER_ID, LATER_MD5, b"later.grf", b"Later"),
        );
        network_after_newgrf_scan();
        // SAFETY: Live item of the isolated game list.
        unsafe {
            let info = &(*added_item).info;
            assert!(!info.compatible);
            assert_eq!((*info.grfconfig[0]).status, GRFStatus::GCS_NOT_FOUND);
            assert_eq!((*info.grfconfig[1]).status, GRFStatus::GCS_UNKNOWN);
            assert_eq!((*info.grfconfig[1]).filename.as_slice(), b"later.grf");
        }

        newgrf_config::insert_grf_config(
            all,
            0,
            make_grf(GRF_ID, KNOWN_MD5, b"offered.grf", b"Installed"),
        );
        network_after_newgrf_scan();
        // SAFETY: Live item of the isolated game list.
        unsafe {
            let info = &(*added_item).info;
            assert!(info.compatible);
            assert_eq!((*info.grfconfig[0]).status, GRFStatus::GCS_UNKNOWN);
            assert_eq!((*info.grfconfig[1]).status, GRFStatus::GCS_UNKNOWN);
        }
    }

    fn coord_wire(kind: u8, payload: &[u8]) -> Vec<u8> {
        let size = u16::try_from(payload.len() + 3).unwrap();
        let mut out = Vec::with_capacity(usize::from(size));
        out.extend_from_slice(&size.to_le_bytes());
        out.push(kind);
        out.extend_from_slice(payload);
        out
    }

    /// Spawn a loopback Game Coordinator peer that records every `CLIENT_CONNECT` for
    /// `+content574`, fails the first attempt, and drains any further queued packets via a
    /// refused-port settle probe.
    fn spawn_dup_coordinator(
        listener: TcpListener,
        refused_port: u16,
    ) -> std::thread::JoinHandle<usize> {
        const CLIENT_CONNECT: u8 = 6;
        const GC_CONNECTING: u8 = 7;
        const SERCLI_CONNECT_FAILED: u8 = 8;
        const GC_CONNECT_FAILED: u8 = 9;
        const GC_DIRECT_CONNECT: u8 = 11;
        const COORD_VER: u8 = 6;
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("coordinator accept");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut connects = 0_usize;
            let mut settled_sent = false;
            loop {
                let mut hdr = [0u8; 3];
                stream.read_exact(&mut hdr).expect("coordinator packet");
                let size = usize::from(u16::from_le_bytes([hdr[0], hdr[1]]));
                let mut payload = vec![0u8; size.saturating_sub(3)];
                stream
                    .read_exact(&mut payload)
                    .expect("coordinator payload");
                if hdr[2] == CLIENT_CONNECT {
                    assert_eq!(payload, [&[COORD_VER][..], b"+content574\0"].concat());
                    connects += 1;
                    if !settled_sent {
                        stream
                            .write_all(&coord_wire(GC_CONNECTING, b"dup\0+content574\0"))
                            .unwrap();
                        stream
                            .write_all(&coord_wire(GC_CONNECT_FAILED, b"dup\0"))
                            .unwrap();
                        let mut direct = b"settle-dup\0".to_vec();
                        direct.push(0);
                        direct.extend_from_slice(b"127.0.0.1\0");
                        direct.extend_from_slice(&refused_port.to_le_bytes());
                        stream
                            .write_all(&coord_wire(GC_DIRECT_CONNECT, &direct))
                            .unwrap();
                        stream.flush().unwrap();
                        settled_sent = true;
                    }
                } else if hdr[2] == SERCLI_CONNECT_FAILED
                    && payload == [&[COORD_VER][..], b"settle-dup\0", &[0][..]].concat()
                {
                    return connects;
                }
            }
        })
    }

    #[expect(
        unsafe_code,
        reason = "reads live items of the isolated test's game list"
    )]
    fn assert_duplicate_invite_code(
        session: &Session,
        frame_services: &Services,
        coord_listener: TcpListener,
        refused_port: u16,
    ) {
        let peer = spawn_dup_coordinator(coord_listener, refused_port);
        network_query_server(b"+content574");
        network_query_server(b"+content574");

        // Before releasing `ottd:resolve`, the duplicate's immediate failure callback already fires
        // while the first request is still pending.
        let item = find_item("+content574");
        assert!(crate::tcp_connect::check_callbacks(session, std::ptr::null_mut()).is_ok());
        assert!(
            !refreshing(item),
            "duplicate connecter must fail immediately"
        );
        // SAFETY: Live item of the isolated game list.
        assert_eq!(unsafe { (*item).status }, NetworkGameStatus::NGLS_OFFLINE);
        assert!(
            crate::network_coordinator::connecting(),
            "first invite-code request must remain pending"
        );

        let deadline = Instant::now() + Duration::from_secs(10);
        while !peer.is_finished() {
            assert!(Instant::now() < deadline, "duplicate coordinator timed out");
            assert!(crate::tcp_connect::check_callbacks(session, std::ptr::null_mut()).is_ok());
            bump_loop();
            assert!(send_receive(session, frame_services, std::ptr::null_mut()).is_ok());
            crate::network_coordinator::send_receive();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            peer.join().expect("coordinator peer succeeded"),
            1,
            "duplicate invite-code query must send only one CLIENT_CONNECT"
        );
        // SAFETY: Live item of the isolated game list.
        assert_eq!(unsafe { (*item).status }, NetworkGameStatus::NGLS_OFFLINE);
    }

    fn assert_query_statuses(
        session: &Session,
        frame_services: &Services,
        coord_listener: TcpListener,
        refused_port: u16,
    ) {
        let cases = [
            (
                "REFUSED",
                refused_port,
                NetworkGameStatus::NGLS_OFFLINE,
                false,
            ),
            (
                "FULL",
                spawn_responder(wire_packet(PacketGameType::PACKET_SERVER_FULL, &[]), false),
                NetworkGameStatus::NGLS_FULL,
                false,
            ),
            (
                "BANNED",
                spawn_responder(
                    wire_packet(PacketGameType::PACKET_SERVER_BANNED, &[]),
                    false,
                ),
                NetworkGameStatus::NGLS_BANNED,
                false,
            ),
            (
                "TOO_OLD",
                spawn_responder(
                    wire_packet(
                        PacketGameType::PACKET_SERVER_ERROR,
                        &[NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED.to_underlying()],
                    ),
                    false,
                ),
                NetworkGameStatus::NGLS_TOO_OLD,
                false,
            ),
            (
                "ERROR",
                spawn_responder(
                    wire_packet(
                        PacketGameType::PACKET_SERVER_ERROR,
                        &[NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying()],
                    ),
                    false,
                ),
                NetworkGameStatus::NGLS_OFFLINE,
                false,
            ),
            (
                "ILLEGAL",
                spawn_responder(
                    wire_packet(PacketGameType::PACKET_SERVER_WELCOME, &[0; 4]),
                    false,
                ),
                NetworkGameStatus::NGLS_OFFLINE,
                false,
            ),
            (
                "HANGUP",
                spawn_responder(Vec::new(), false),
                NetworkGameStatus::NGLS_OFFLINE,
                false,
            ),
            (
                "SILENT",
                spawn_responder(Vec::new(), true),
                NetworkGameStatus::NGLS_OFFLINE,
                true,
            ),
            (
                "ONLINE",
                spawn_responder(
                    wire_packet(
                        PacketGameType::PACKET_SERVER_GAME_INFO,
                        &game_info_payload(b"Online730"),
                    ),
                    false,
                ),
                NetworkGameStatus::NGLS_ONLINE,
                false,
            ),
        ];
        for (label, port, expected, age) in cases {
            let addr = format!("127.0.0.1:{port}");
            network_query_server(addr.as_bytes());
            assert_eq!(
                wait_query(session, frame_services, &addr, age),
                expected,
                "{label}"
            );
        }

        // Duplicate invite-code query (`CODE`): assert one outbound request and immediate second failure.
        assert_duplicate_invite_code(session, frame_services, coord_listener, refused_port);
    }

    /// Loopback TCP queries for every refusal/timeout/duplicate-code status, manual server list
    /// add/remove/host-list rebuild, and `network_after_newgrf_scan` (replaces retired query &
    /// gamelist fixture probes).
    #[test]
    #[expect(unsafe_code, reason = "sets test env var in isolated child process")]
    fn loopback_queries_handle_refusals_timeouts_host_list_and_newgrf_rescan() {
        isolate_test!(isolate_test_record);
        let shared = leak(crate::services::Services {
            revision: fixture_revision,
            ..tt::SHARED
        });
        crate::services_assert::bind_test_services(shared, true);
        assert!(crate::network_core::network_core_initialize());
        crate::network::set_network_available(true);
        crate::window_func::testing::bind();
        crate::thread::testing::observe_new_threads(wait_loop_end);

        let frame_services = leak(Services {
            command: leak(crate::network_command::Services {
                company: leak(crate::company::Services {
                    shared,
                    finance: &tt::FINANCE,
                    ..tt::COMPANY
                }),
                ..tt::NETWORK_COMMAND
            }),
        });
        let session = leak(Session {
            failed: not_failed,
            ..tt::SESSION
        });

        let coord_listener = TcpListener::bind("127.0.0.1:0").expect("coordinator listener");
        let coord_port = coord_listener.local_addr().unwrap().port();
        let refused_port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // SAFETY: Isolated test before spawning threads.
        unsafe {
            std::env::set_var("OTTD_COORDINATOR_CS", format!("127.0.0.1:{coord_port}"));
        }

        let all = newgrf_config::all_grfs();
        newgrf_config::insert_grf_config(
            all,
            0,
            make_grf(GRF_ID, KNOWN_MD5, b"offered.grf", b"Installed"),
        );

        assert_query_statuses(session, frame_services, coord_listener, refused_port);
        assert_host_list_and_rescan(session, frame_services, all);

        bump_loop();
        shutdown();
        crate::network_coordinator::shutdown();
        crate::tcp_connect::kill_all();
        newgrf_config::clear_grf_config_list(all);
    }
}
