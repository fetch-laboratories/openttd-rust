/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Unit and loopback integration tests for `network_coordinator.rs` (replacing the retired
//! `coordinator_protocol.py` `CLIENT_STEPS` console-adapter probe).

use super::*;
use crate::network_gamelist::{self, items};
use crate::network_internal::network_query_server;
use crate::network_query;
use crate::newgrf_config::{self, GRFConfig, GRFIdentifier, GRFStatus};
use crate::rev::RevisionVariables;
use crate::services_assert::isolate_test;
use crate::tcp_game::PacketGameType;
use crate::tcp_stun::PacketStunType;
use crate::tcp_turn::PacketTurnType;
use crate::test_kit::leak;
use crate::test_tables as tt;
use crate::window::installed::{NO_WINDOWS, RustWindows};
use crate::window_func::testing::Effect;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const REVISION: &[u8] = b"20261227-fixture-g14ec60f248";
const GRF_ID: u32 = u32::from_le_bytes(*b"OR\x13\x94");
const LATER_ID: u32 = u32::from_le_bytes(*b"OR\x13\x95");
const KNOWN_MD5: [u8; 16] = [0xAA; 16];

/// At the moment itself the pause between two attempts has ended, and neither the next update
/// nor the end of an idle connection is due. No scenario's clock stands still on a moment.
#[test]
fn a_moment_ends_a_pause_and_nothing_else_is_due_at_it() {
    const NOW: i64 = 1_000_000_000_000;
    const BACKOFF: i64 = 32_000_000_000;
    const IDLE: i64 = 60_000_000_000;
    assert!(is_throttled(NOW + BACKOFF - 1, NOW, 32));
    assert!(!is_throttled(NOW + BACKOFF, NOW, 32));

    assert!(!is_update_due(NOW, NOW));
    assert!(is_update_due(NOW + 1, NOW));

    assert!(!is_idle(NOW + IDLE, NOW));
    assert!(is_idle(NOW + IDLE + 1, NOW));
}

// Wire helpers mirroring `coordinator_protocol.py`.
const GC_ERROR: u8 = 0;
const GC_LISTING: u8 = 5;
const CLIENT_CONNECT: u8 = 6;
const GC_CONNECTING: u8 = 7;
const SERCLI_CONNECT_FAILED: u8 = 8;
const GC_CONNECT_FAILED: u8 = 9;
const CLIENT_CONNECTED: u8 = 10;
const GC_DIRECT_CONNECT: u8 = 11;
const GC_STUN_REQUEST: u8 = 12;
const SERCLI_STUN_RESULT: u8 = 13;
const GC_STUN_CONNECT: u8 = 14;
const GC_NEWGRF_LOOKUP: u8 = 15;
const GC_TURN_CONNECT: u8 = 16;
const CLIENT_LISTING: u8 = 4;

const TURN_ERROR: u8 = 0;
const TURN_SERCLI_CONNECT: u8 = 1;
const TURN_CONNECTED: u8 = 2;

fn wire(kind: u8, payload: &[u8]) -> Vec<u8> {
    let size = u16::try_from(payload.len() + 3).unwrap();
    let mut out = Vec::with_capacity(usize::from(size));
    out.extend_from_slice(&size.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(payload);
    out
}

fn cstr(s: &[u8]) -> Vec<u8> {
    let mut out = s.to_vec();
    out.push(0);
    out
}

fn read_packet(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut hdr = [0u8; 3];
    stream.read_exact(&mut hdr).ok()?;
    let size = usize::from(u16::from_le_bytes([hdr[0], hdr[1]]));
    let mut payload = vec![0u8; size.saturating_sub(3)];
    stream.read_exact(&mut payload).ok()?;
    Some((hdr[2], payload))
}

fn send_packet(stream: &mut TcpStream, kind: u8, payload: &[u8]) {
    stream.write_all(&wire(kind, payload)).unwrap();
    stream.flush().unwrap();
}

fn wait_closed(stream: &mut TcpStream) {
    let mut buf = [0u8; 64];
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionAborted
                ) =>
            {
                return;
            }
            Err(e) => panic!("wait_closed unexpected error: {e}"),
        }
    }
    panic!("wait_closed timed out");
}

fn game_info_wire(name: &[u8], lookup_indices: Option<&[u32]>) -> Vec<u8> {
    let mut out = vec![NETWORK_GAME_INFO_VERSION];
    out.extend_from_slice(&0x1234_u64.to_le_bytes());
    if let Some(indices) = lookup_indices {
        out.push(2); // NST_LOOKUP_ID
        out.extend_from_slice(&574_u32.to_le_bytes());
        out.extend_from_slice(b"Script730\0");
        out.push(u8::try_from(indices.len()).unwrap());
        for &idx in indices {
            out.extend_from_slice(&idx.to_le_bytes());
        }
    } else {
        out.push(1); // NST_GRFID_MD5_NAME
        out.extend_from_slice(&574_u32.to_le_bytes());
        out.extend_from_slice(b"Script730\0");
        out.push(0); // 0 GRFs so compatible == true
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

fn answer_game_query(mut peer: TcpStream, gc: &mut TcpStream) {
    peer.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let (kind, _) = read_packet(&mut peer).expect("CLIENT_GAME_INFO");
    assert_eq!(
        kind,
        PacketGameType::PACKET_CLIENT_GAME_INFO.to_underlying()
    );
    send_packet(
        &mut peer,
        PacketGameType::PACKET_SERVER_GAME_INFO.to_underlying(),
        &game_info_wire(b"Server730", None),
    );
    wait_closed(&mut peer);
    let (ckind, _) = read_packet(gc).expect("CLIENT_CONNECTED");
    assert_eq!(ckind, CLIENT_CONNECTED);
}

fn expect_connect_failed(gc: &mut TcpStream, token: &[u8], tracking: u8) {
    let (kind, payload) = read_packet(gc).expect("SERCLI_CONNECT_FAILED");
    let mut expected = vec![NETWORK_COORDINATOR_VERSION];
    expected.extend_from_slice(token);
    expected.push(0);
    expected.push(tracking);
    assert_eq!((kind, payload), (SERCLI_CONNECT_FAILED, expected));
}

fn expect_client_connect(gc: &mut TcpStream, code: &[u8]) {
    let (kind, payload) = read_packet(gc).expect("CLIENT_CONNECT");
    let mut expected = vec![NETWORK_COORDINATOR_VERSION];
    expected.extend_from_slice(code);
    expected.push(0);
    assert_eq!((kind, payload), (CLIENT_CONNECT, expected));
}

fn send_direct(gc: &mut TcpStream, token: &[u8], tracking: u8, addr: SocketAddr) {
    let mut payload = cstr(token);
    payload.push(tracking);
    let host = match addr {
        SocketAddr::V4(v4) => v4.ip().to_string(),
        SocketAddr::V6(v6) => format!("[{}]", v6.ip()),
    };
    payload.extend_from_slice(host.as_bytes());
    payload.push(0);
    payload.extend_from_slice(&addr.port().to_le_bytes());
    send_packet(gc, GC_DIRECT_CONNECT, &payload);
}

fn send_stun_connect(gc: &mut TcpStream, token: &[u8], tracking: u8, family: u8, addr: SocketAddr) {
    let mut payload = cstr(token);
    payload.push(tracking);
    payload.push(family);
    let host = match addr {
        SocketAddr::V4(v4) => v4.ip().to_string(),
        SocketAddr::V6(v6) => format!("[{}]", v6.ip()),
    };
    payload.extend_from_slice(host.as_bytes());
    payload.push(0);
    payload.extend_from_slice(&addr.port().to_le_bytes());
    send_packet(gc, GC_STUN_CONNECT, &payload);
}

fn send_turn_connect(gc: &mut TcpStream, token: &[u8], tracking: u8, port: u16) {
    let mut payload = cstr(token);
    payload.push(tracking);
    payload.extend_from_slice(b"ticket-");
    payload.extend_from_slice(token);
    payload.push(0);
    payload.extend_from_slice(format!("127.0.0.1:{port}").as_bytes());
    payload.push(0);
    send_packet(gc, GC_TURN_CONNECT, &payload);
}

/// Ask the client to attempt a direct connect to a refused port under a settle token, returning any
/// packets the client sent before reporting the settle failure.
fn settle(gc: &mut TcpStream, refused: SocketAddr, name: &str) -> Vec<(u8, Vec<u8>)> {
    let token = format!("settle-{name}");
    send_direct(gc, token.as_bytes(), 0, refused);
    let mut expected = vec![NETWORK_COORDINATOR_VERSION];
    expected.extend_from_slice(token.as_bytes());
    expected.push(0);
    expected.push(0);
    let mut other = Vec::new();
    loop {
        let pkt = read_packet(gc).expect("settle packet");
        if pkt == (SERCLI_CONNECT_FAILED, expected.clone()) {
            return other;
        }
        other.push(pkt);
    }
}

fn read_stun_results(gc: &mut TcpStream, token: &[u8]) -> (bool, bool) {
    let af4 = u8::try_from(AF_INET).unwrap();
    let af6 = u8::try_from(AF_INET6).unwrap();
    let (mut ok4, mut ok6) = (None, None);
    while ok4.is_none() || ok6.is_none() {
        let (kind, payload) = read_packet(gc).expect("SERCLI_STUN_RESULT");
        assert_eq!(kind, SERCLI_STUN_RESULT);
        assert_eq!(payload[0], NETWORK_COORDINATOR_VERSION);
        let nul = payload[1..].iter().position(|&b| b == 0).unwrap() + 1;
        assert_eq!(&payload[1..nul], token);
        let fam = payload[nul + 1];
        let res = payload[nul + 2] != 0;
        if fam == af4 {
            ok4 = Some(res);
        } else if fam == af6 {
            ok6 = Some(res);
        } else {
            panic!("unexpected STUN family {fam}");
        }
    }
    (ok4.unwrap(), ok6.unwrap())
}

fn accept_turn(turn: &TcpListener, token: &[u8]) -> TcpStream {
    let (mut stream, _) = turn.accept().expect("TURN accept");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let (kind, payload) = read_packet(&mut stream).expect("TURN_SERCLI_CONNECT");
    assert_eq!(
        kind,
        PacketTurnType::PACKET_TURN_SERCLI_CONNECT.to_underlying()
    );
    let expected_suffix = [b"ticket-", token, b"\0"].concat();
    assert!(payload.ends_with(&expected_suffix));
    stream
}

fn lookup_payload(cursor: u32, entries: &[(u32, u32, [u8; 16], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&cursor.to_le_bytes());
    out.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_le_bytes());
    for &(idx, grfid, md5, name) in entries {
        out.extend_from_slice(&idx.to_le_bytes());
        out.extend_from_slice(&grfid.to_le_bytes());
        out.extend_from_slice(&md5);
        out.extend_from_slice(name);
        out.push(0);
    }
    out
}

fn listing_payload(count: u16, servers: &[(&[u8], Vec<u8>)]) -> Vec<u8> {
    let mut out = count.to_le_bytes().to_vec();
    for (addr, info) in servers {
        out.extend_from_slice(addr);
        out.push(0);
        out.extend_from_slice(info);
    }
    out
}

/// Bind IPv4 and (when `tcp_connect`'s `AI_ADDRCONFIG` lookup resolves `localhost` to IPv6) IPv6
/// loopback STUN listeners on the same port.
fn bind_stun_listeners() -> (u16, TcpListener, Option<TcpListener>) {
    use crate::address::AddrInfo;
    use crate::os_abstraction::system::{AI_ADDRCONFIG, SOCK_STREAM};
    let has_localhost_v6 = AddrInfo::lookup(
        Some(c"localhost"),
        c"1",
        (AF_UNSPEC, SOCK_STREAM, AI_ADDRCONFIG),
    )
    .is_ok_and(|ai| ai.iter().any(|node| node.ai_family == AF_INET6));
    for _ in 0..32 {
        let v4 = TcpListener::bind("127.0.0.1:0").expect("STUN v4 listener");
        let port = v4.local_addr().unwrap().port();
        if !has_localhost_v6 {
            return (port, v4, None);
        }
        if let Ok(v6) = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))) {
            return (port, v4, Some(v6));
        }
    }
    let v4 = TcpListener::bind("127.0.0.1:0").expect("STUN v4 fallback");
    let port = v4.local_addr().unwrap().port();
    (port, v4, None)
}

type AskRelayCall = (Vec<u8>, Vec<u8>, Vec<u8>);

static RESOLVE_GATE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
static ASK_RELAY: OnceLock<Mutex<Vec<AskRelayCall>>> = OnceLock::new();
static TEST_WINDOWS: RustWindows = RustWindows {
    show_network_ask_relay: |code, conn, token| {
        ASK_RELAY
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .push((code, conn, token));
    },
    ..NO_WINDOWS
};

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

extern "C" fn test_command() -> &'static crate::services::CommandServices {
    leak(crate::services::CommandServices {
        shared: crate::services_assert::shared(),
        ..tt::COMMANDS
    })
}

extern "C" fn not_failed(_: *mut Frame) -> bool {
    false
}

fn assert_settle_empty(gc: &mut TcpStream, refused: SocketAddr, name: &str) {
    assert_eq!(settle(gc, refused, name), Vec::new());
}

#[expect(
    unsafe_code,
    reason = "reads isolated game-list item status owned by the current test"
)]
fn status_of(addr: &[u8]) -> Option<NetworkGameStatus> {
    items().find_map(|it| {
        // SAFETY: Live item of the isolated game list.
        unsafe { ((*it).connection_string.as_slice() == addr).then_some((*it).status) }
    })
}

#[expect(
    unsafe_code,
    reason = "reads isolated game-list item pointers owned by the current test"
)]
fn find_game_item(addr: &[u8]) -> *mut crate::network_gamelist::NetworkGame {
    items()
        .find(|&it| {
            // SAFETY: Live item of the isolated game list.
            unsafe { (*it).connection_string.as_slice() == addr }
        })
        .expect("item in game list")
}

#[expect(
    unsafe_code,
    reason = "reads isolated game-list item status after refresh completes"
)]
fn item_status(item: *mut crate::network_gamelist::NetworkGame) -> NetworkGameStatus {
    // SAFETY: Live item of the isolated game list.
    unsafe { (*item).status }
}

#[expect(unsafe_code, reason = "inspects isolated game-list GRF lookup results")]
fn assert_listing1_grfs() {
    let listed_item = find_game_item(b"+listed");
    // SAFETY: Live item of the isolated game list.
    unsafe {
        let info = &(*listed_item).info;
        assert_eq!(info.grfconfig.len(), 2);
        assert_eq!((*info.grfconfig[0]).status, GRFStatus::GCS_UNKNOWN);
        assert_eq!((*info.grfconfig[1]).status, GRFStatus::GCS_NOT_FOUND);
        assert_eq!(
            (*info.grfconfig[1]).get_name().bytes(),
            b"Later in the table"
        );
    }
    let unread_item = find_game_item(b"+unread");
    // SAFETY: Live item of the isolated game list.
    unsafe {
        // Stopped at unknown lookup index 4, so only index 3 was read and server_name is empty.
        assert_eq!((*unread_item).info.grfconfig.len(), 1);
        assert_eq!((*unread_item).info.server_name.as_slice(), b"");
    }
}

struct ServerRig {
    coord_listener: TcpListener,
    stun4: TcpListener,
    stun6: Option<TcpListener>,
    turn_listener: TcpListener,
    game4: TcpListener,
    game6: Option<TcpListener>,
    game4_addr: SocketAddr,
    game6_addr: Option<SocketAddr>,
    refused4: SocketAddr,
    refused6: Option<SocketAddr>,
    has_v6: bool,
    turn_port: u16,
    step_rx: std::sync::mpsc::Receiver<&'static str>,
    done_tx: std::sync::mpsc::Sender<&'static str>,
}

impl ServerRig {
    fn step(&self, name: &'static str) {
        assert_eq!(self.step_rx.recv().unwrap(), name);
    }

    fn done(&self, name: &'static str) {
        self.done_tx.send(name).unwrap();
    }

    fn accept_gc(&self) -> TcpStream {
        let (gc, _) = self.coord_listener.accept().expect("GC accept");
        gc.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        gc
    }

    fn accept_stun(&self, gc: &mut TcpStream, token: &[u8]) -> (TcpStream, Option<TcpStream>) {
        send_packet(gc, GC_STUN_REQUEST, &cstr(token));
        let (mut s4, _) = self.stun4.accept().expect("STUN4 accept");
        s4.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let (k4, _) = read_packet(&mut s4).expect("SERCLI_STUN v4");
        assert_eq!(k4, PacketStunType::PACKET_STUN_SERCLI_STUN.to_underlying());
        let s6 = self.stun6.as_ref().map(|l6| {
            let (mut s6, _) = l6.accept().expect("STUN6 accept");
            s6.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let (k6, _) = read_packet(&mut s6).expect("SERCLI_STUN v6");
            assert_eq!(k6, PacketStunType::PACKET_STUN_SERCLI_STUN.to_underlying());
            s6
        });
        let (ok4, ok6) = read_stun_results(gc, token);
        assert!(ok4);
        assert_eq!(ok6, self.has_v6);
        (s4, s6)
    }

    fn run_direct_all_and_stun(&self) -> TcpStream {
        let af4 = u8::try_from(AF_INET).unwrap();
        let af6 = u8::try_from(AF_INET6).unwrap();

        // 1. +direct
        self.step("direct");
        let mut gc = self.accept_gc();
        expect_client_connect(&mut gc, b"+direct");
        send_packet(
            &mut gc,
            GC_CONNECTING,
            &[cstr(b"direct"), cstr(b"+direct")].concat(),
        );
        send_direct(&mut gc, b"direct", 1, self.game4_addr);
        let (peer, _) = self.game4.accept().expect("direct game peer");
        answer_game_query(peer, &mut gc);
        self.done("direct");

        // 2. +all (direct refused -> STUN -> STUN connect refused -> TURN -> query)
        self.step("all");
        expect_client_connect(&mut gc, b"+all");
        send_packet(
            &mut gc,
            GC_CONNECTING,
            &[cstr(b"all"), cstr(b"+all")].concat(),
        );
        send_direct(&mut gc, b"all", 1, self.refused4);
        expect_connect_failed(&mut gc, b"all", 1);
        let (mut s4, mut s6) = self.accept_stun(&mut gc, b"all");
        if let Some(ref mut s6_stream) = s6 {
            send_stun_connect(&mut gc, b"all", 2, af6, self.refused6.unwrap());
            expect_connect_failed(&mut gc, b"all", 2);
            wait_closed(s6_stream);
        }
        send_stun_connect(&mut gc, b"all", 3, af4, self.refused4);
        expect_connect_failed(&mut gc, b"all", 3);
        wait_closed(&mut s4);
        send_turn_connect(&mut gc, b"all", 4, self.turn_port);
        let mut relay = accept_turn(&self.turn_listener, b"all");
        // Illegal/unknown TURN packets before TURN_CONNECTED are ignored without closing.
        send_packet(&mut relay, TURN_SERCLI_CONNECT, &[]);
        send_packet(&mut relay, 99, &[]);
        send_packet(&mut relay, TURN_CONNECTED, &cstr(b"203.0.113.12"));
        answer_game_query(relay, &mut gc);
        self.done("all");

        // 3. +stun (bad family + bad token ignored, then STUN local-port reuse!)
        self.step("stun");
        expect_client_connect(&mut gc, b"+stun");
        send_packet(
            &mut gc,
            GC_CONNECTING,
            &[cstr(b"stun"), cstr(b"+stun")].concat(),
        );
        let (mut s4, mut s6) = self.accept_stun(&mut gc, b"stun");
        send_stun_connect(&mut gc, b"stun", 1, 3, self.refused4);
        send_stun_connect(&mut gc, b"none", 1, af4, self.refused4);
        let (peer, expected_local_port) = if let (Some(g6), Some(s6_stream)) = (&self.game6, &s6) {
            send_stun_connect(&mut gc, b"stun", 1, af6, self.game6_addr.unwrap());
            let (p, _) = g6.accept().expect("stun6 game peer");
            (p, s6_stream.peer_addr().unwrap().port())
        } else {
            send_stun_connect(&mut gc, b"stun", 1, af4, self.game4_addr);
            let (p, _) = self.game4.accept().expect("stun4 game peer");
            (p, s4.peer_addr().unwrap().port())
        };
        assert_eq!(
            peer.peer_addr().unwrap().port(),
            expected_local_port,
            "STUN connect must reuse STUN socket's local port"
        );
        answer_game_query(peer, &mut gc);
        wait_closed(&mut s4);
        if let Some(ref mut s6_stream) = s6 {
            wait_closed(s6_stream);
        }
        self.done("stun");
        gc
    }

    fn run_stun_fail_and_relay_policy(&self, gc: &mut TcpStream) {
        // 4. +nostun (STUN server refused -> both families report false)
        self.step("nostun");
        expect_client_connect(gc, b"+nostun");
        send_packet(
            gc,
            GC_CONNECTING,
            &[cstr(b"nostun"), cstr(b"+nostun")].concat(),
        );
        send_packet(gc, GC_STUN_REQUEST, &cstr(b"nostun"));
        let (ok4, ok6) = read_stun_results(gc, b"nostun");
        assert!(!ok4 && !ok6);
        send_packet(gc, GC_CONNECT_FAILED, &cstr(b"nostun"));
        assert_settle_empty(gc, self.refused4, "nostun");
        self.done("nostun");

        // 5. +never (use_relay_service = NEVER -> immediate CONNECT_FAILED tracking 0)
        self.step("never");
        expect_client_connect(gc, b"+never");
        send_packet(
            gc,
            GC_CONNECTING,
            &[cstr(b"never"), cstr(b"+never")].concat(),
        );
        send_turn_connect(gc, b"never", 1, self.turn_port);
        expect_connect_failed(gc, b"never", 0);
        send_packet(gc, GC_CONNECT_FAILED, &cstr(b"never"));
        assert_settle_empty(gc, self.refused4, "never");
        self.done("never");

        // 6. +ask (use_relay_service = ASK -> question opens, says nothing; GC_CONNECT_FAILED
        //    closes WC_NETWORK_ASK_RELAY and says nothing)
        self.step("ask-open");
        expect_client_connect(gc, b"+ask");
        send_packet(gc, GC_CONNECTING, &[cstr(b"ask"), cstr(b"+ask")].concat());
        send_turn_connect(gc, b"ask", 1, self.turn_port);
        assert_settle_empty(gc, self.refused4, "ask-open");
        self.done("ask-open");

        self.step("ask-fail");
        send_packet(gc, GC_CONNECT_FAILED, &cstr(b"ask"));
        assert_settle_empty(gc, self.refused4, "ask-fail");
        self.done("ask-fail");
    }

    fn run_turn_and_bad(&self, gc: &mut TcpStream) {
        // 7. +turn (refused, TURN_ERROR, replacement + hangup, and stranger token)
        self.step("turn");
        expect_client_connect(gc, b"+turn");
        send_packet(gc, GC_CONNECTING, &[cstr(b"turn"), cstr(b"+turn")].concat());
        send_turn_connect(gc, b"turn", 1, self.refused4.port());
        expect_connect_failed(gc, b"turn", 1);
        send_turn_connect(gc, b"turn", 2, self.turn_port);
        let mut relay1 = accept_turn(&self.turn_listener, b"turn");
        send_packet(&mut relay1, TURN_ERROR, &[]);
        expect_connect_failed(gc, b"turn", 2);
        send_turn_connect(gc, b"turn", 3, self.turn_port);
        wait_closed(&mut relay1);
        let relay2 = accept_turn(&self.turn_listener, b"turn");
        drop(relay2);
        assert_settle_empty(gc, self.refused4, "turn-hangup");
        send_packet(gc, GC_CONNECT_FAILED, &cstr(b"turn"));
        assert_settle_empty(gc, self.refused4, "turn-failed");
        send_turn_connect(gc, b"stranger", 5, self.turn_port);
        expect_connect_failed(gc, b"stranger", 0);
        self.done("turn");

        // 8. +bad (invalid invite codes + illegal/unknown packets keep connection open)
        self.step("bad");
        expect_client_connect(gc, b"+bad");
        let invalid = NetworkCoordinatorErrorType::NETWORK_COORDINATOR_ERROR_INVALID_INVITE_CODE
            .to_underlying();
        send_packet(gc, GC_ERROR, &[&[invalid][..], &cstr(b"+bad")].concat());
        send_packet(
            gc,
            GC_ERROR,
            &[&[invalid][..], &cstr(b"+stranger")].concat(),
        );
        send_packet(gc, CLIENT_LISTING, &[]);
        send_packet(gc, 99, &[]);
        send_packet(gc, GC_CONNECT_FAILED, &cstr(b"nobody"));
        assert_settle_empty(gc, self.refused4, "bad");
        self.done("bad");
    }

    fn run_disconnects_and_pending(&self, mut gc: TcpStream) -> TcpStream {
        // 9. +closes / +zero / +unlisted / +truncated (each closes coordinator connection)
        self.step("closes");
        expect_client_connect(&mut gc, b"+closes");
        send_packet(
            &mut gc,
            GC_CONNECTING,
            &[cstr(b"token"), cstr(b"+unasked")].concat(),
        );
        wait_closed(&mut gc);
        self.done("closes");

        for (step, err_code) in [("zero", 0_u8), ("unlisted", 77_u8)] {
            self.step(step);
            gc = self.accept_gc();
            expect_client_connect(&mut gc, format!("+{step}").as_bytes());
            send_packet(
                &mut gc,
                GC_ERROR,
                &[&[err_code][..], &cstr(b"detail668")].concat(),
            );
            wait_closed(&mut gc);
            self.done(step);
        }

        self.step("truncated");
        gc = self.accept_gc();
        expect_client_connect(&mut gc, b"+truncated");
        send_packet(&mut gc, GC_CONNECT_FAILED, b"cut");
        send_packet(&mut gc, GC_CONNECT_FAILED, &cstr(b"whole"));
        wait_closed(&mut gc);
        self.done("truncated");

        // 10. +one/+two/+three/+four pending disconnect, then +after reports "a","b","c" sorted!
        self.step("pending");
        gc = self.accept_gc();
        for (code, tok) in [
            (&b"+one"[..], &b"b"[..]),
            (b"+two", b"c"),
            (b"+three", b"a"),
        ] {
            expect_client_connect(&mut gc, code);
            send_packet(&mut gc, GC_CONNECTING, &[cstr(tok), cstr(code)].concat());
        }
        expect_client_connect(&mut gc, b"+four");
        let (mut p_s4, mut p_s6) = self.accept_stun(&mut gc, b"c");
        send_turn_connect(&mut gc, b"b", 1, self.turn_port);
        let mut p_relay = accept_turn(&self.turn_listener, b"b");
        drop(gc);
        wait_closed(&mut p_s4);
        if let Some(ref mut s6_stream) = p_s6 {
            wait_closed(s6_stream);
        }
        wait_closed(&mut p_relay);
        self.done("pending");

        self.step("after");
        gc = self.accept_gc();
        for tok in [&b"a"[..], b"b", b"c"] {
            expect_connect_failed(&mut gc, tok, 0);
        }
        expect_client_connect(&mut gc, b"+after");
        send_packet(
            &mut gc,
            GC_CONNECTING,
            &[cstr(b"after"), cstr(b"+after")].concat(),
        );
        send_direct(&mut gc, b"after", 1, self.game4_addr);
        let (peer, _) = self.game4.accept().expect("after game peer");
        answer_game_query(peer, &mut gc);
        self.done("after");
        gc
    }

    fn run_listing_and_idle(&self, gc: &mut TcpStream) {
        // 11. get_listing() x2 + GC_NEWGRF_LOOKUP cursor 42 -> 43 + 257 u8 wrap + expiry
        self.step("listing1");
        let (lkind, lpay) = read_packet(gc).expect("CLIENT_LISTING 1");
        assert_eq!(lkind, CLIENT_LISTING);
        assert_eq!(&lpay[lpay.len() - 4..], &0_u32.to_le_bytes());
        send_packet(
            gc,
            GC_NEWGRF_LOOKUP,
            &lookup_payload(
                42,
                &[
                    (3, GRF_ID, KNOWN_MD5, b"Known by the table"),
                    (5, LATER_ID, [0; 16], b"Later in the table"),
                ],
            ),
        );
        send_packet(
            gc,
            GC_NEWGRF_LOOKUP,
            &lookup_payload(43, &[(0x10000, u32::from_le_bytes(*b"NONE"), [1; 16], b"")]),
        );
        send_packet(
            gc,
            GC_LISTING,
            &listing_payload(
                2,
                &[
                    (b"+listed", game_info_wire(b"Listed668", Some(&[3, 5]))),
                    (
                        b"192.0.2.1:3979",
                        game_info_wire(b"Second668", Some(&[0x10000])),
                    ),
                ],
            ),
        );
        send_packet(
            gc,
            GC_LISTING,
            &listing_payload(
                1,
                &[(b"+unread", game_info_wire(b"Unread668", Some(&[3, 4])))],
            ),
        );
        assert_settle_empty(gc, self.refused4, "listing1");
        self.done("listing1");

        self.step("listing2");
        let (lkind2, lpay2) = read_packet(gc).expect("CLIENT_LISTING 2");
        assert_eq!(lkind2, CLIENT_LISTING);
        assert_eq!(&lpay2[lpay2.len() - 4..], &43_u32.to_le_bytes());
        // Count 257 wraps to 1 in u8 -> only "+listed" is read, "+257" is ignored.
        send_packet(
            gc,
            GC_LISTING,
            &listing_payload(
                257,
                &[
                    (b"+listed", game_info_wire(b"Listed668", Some(&[3, 5]))),
                    (b"+257", game_info_wire(b"Second668", Some(&[0x10000]))),
                ],
            ),
        );
        send_packet(gc, GC_LISTING, &listing_payload(0, &[]));
        assert_settle_empty(gc, self.refused4, "listing2");
        self.done("listing2");

        // 12. Idle timeout: 50s stays alive and resets on packet; 61s closes cleanly.
        self.step("idle-alive");
        assert_settle_empty(gc, self.refused4, "idle-alive");
        self.done("idle-alive");

        self.step("idle-close");
        wait_closed(gc);
        self.done("idle-close");
    }

    fn run(self) {
        let mut gc = self.run_direct_all_and_stun();
        self.run_stun_fail_and_relay_policy(&mut gc);
        self.run_turn_and_bad(&mut gc);
        let mut gc = self.run_disconnects_and_pending(gc);
        self.run_listing_and_idle(&mut gc);
    }
}

struct ClientDriver {
    session: &'static Session,
    frame_services: &'static crate::network_frame::Services,
    step_tx: std::sync::mpsc::Sender<&'static str>,
    done_rx: std::sync::mpsc::Receiver<&'static str>,
}

impl ClientDriver {
    fn pump(&self) {
        assert!(tcp_connect::check_callbacks(self.session, std::ptr::null_mut()).is_ok());
        bump_loop();
        assert!(
            network_query::send_receive(self.session, self.frame_services, std::ptr::null_mut())
                .is_ok()
        );
        send_receive();
    }

    fn run_step(&self, step: &'static str) {
        self.step_tx.send(step).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match self.done_rx.try_recv() {
                Ok(got) => {
                    assert_eq!(got, step);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    assert!(Instant::now() < deadline, "timed out on step {step}");
                    self.pump();
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    panic!("server thread exited before finishing step {step}");
                }
            }
        }
    }

    fn wait_done(&self, addr: &[u8], expected: NetworkGameStatus) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let item = find_game_item(addr);
            if !network_gamelist::refreshing(item) {
                assert_eq!(
                    item_status(item),
                    expected,
                    "{}",
                    String::from_utf8_lossy(addr)
                );
                return;
            }
            assert!(
                Instant::now() < deadline,
                "still refreshing {}",
                String::from_utf8_lossy(addr)
            );
            self.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn exercise_connect_and_relay(
        &self,
        ask_relay: &Mutex<Vec<AskRelayCall>>,
        stun_cs_refused: &str,
        stun_cs_live: &str,
        turn_port: u16,
    ) {
        settings_client()
            .network
            .use_relay_service
            .set(UseRelayService::URS_ALLOW.to_underlying());

        // 1..3: +direct, +all, +stun
        for (step, code) in [
            ("direct", &b"+direct"[..]),
            ("all", b"+all"),
            ("stun", b"+stun"),
        ] {
            network_query_server(code);
            self.run_step(step);
            self.wait_done(code, NetworkGameStatus::NGLS_ONLINE);
        }

        // 4. +nostun (switch OTTD_STUN_CS to refused port while no resolver is active)
        self.pump();
        crate::network_config::tests::set("OTTD_STUN_CS", Some(stun_cs_refused));
        network_query_server(b"+nostun");
        self.run_step("nostun");
        self.wait_done(b"+nostun", NetworkGameStatus::NGLS_OFFLINE);
        self.pump();
        crate::network_config::tests::set("OTTD_STUN_CS", Some(stun_cs_live));

        // 5. +never
        settings_client()
            .network
            .use_relay_service
            .set(UseRelayService::URS_NEVER.to_underlying());
        network_query_server(b"+never");
        self.run_step("never");
        self.wait_done(b"+never", NetworkGameStatus::NGLS_OFFLINE);

        // 6. +ask
        settings_client()
            .network
            .use_relay_service
            .set(UseRelayService::URS_ASK.to_underlying());
        ask_relay.lock().unwrap().clear();
        crate::window_func::testing::take();
        network_query_server(b"+ask");
        self.run_step("ask-open");
        {
            let asked = ask_relay.lock().unwrap();
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].0, b"+ask");
            assert_eq!(asked[0].1, format!("127.0.0.1:{turn_port}").as_bytes());
            assert_eq!(asked[0].2, b"ask");
        }
        crate::window_func::testing::take();
        self.run_step("ask-fail");
        self.wait_done(b"+ask", NetworkGameStatus::NGLS_OFFLINE);
        assert!(
            crate::window_func::testing::take().contains(&Effect::CloseWindowByClass(
                WindowClass::WC_NETWORK_ASK_RELAY,
                NetworkRelayWindowCloseData::NRWCD_HANDLED
                    .to_underlying()
                    .into(),
            ))
        );
    }

    fn exercise_errors_listing_and_idle(&self) {
        // 7..9: +turn, +bad, +closes, +zero, +unlisted, +truncated
        settings_client()
            .network
            .use_relay_service
            .set(UseRelayService::URS_ALLOW.to_underlying());
        for (step, code) in [
            ("turn", &b"+turn"[..]),
            ("bad", b"+bad"),
            ("closes", b"+closes"),
            ("zero", b"+zero"),
            ("unlisted", b"+unlisted"),
            ("truncated", b"+truncated"),
        ] {
            network_query_server(code);
            self.run_step(step);
            self.wait_done(code, NetworkGameStatus::NGLS_OFFLINE);
        }

        // 10. +one..+four pending disconnect, then +after
        for code in [&b"+one"[..], b"+two", b"+three", b"+four"] {
            network_query_server(code);
        }
        self.run_step("pending");
        for code in [&b"+one"[..], b"+two", b"+three", b"+four"] {
            self.wait_done(code, NetworkGameStatus::NGLS_OFFLINE);
        }
        network_query_server(b"+after");
        self.run_step("after");
        self.wait_done(b"+after", NetworkGameStatus::NGLS_ONLINE);

        // 11. get_listing() x2 + cursor + u8 wrap + expiry
        get_listing();
        self.run_step("listing1");
        assert_eq!(status_of(b"+listed"), Some(NetworkGameStatus::NGLS_ONLINE));
        assert_eq!(
            status_of(b"192.0.2.1:3979"),
            Some(NetworkGameStatus::NGLS_ONLINE)
        );
        assert_eq!(status_of(b"+unread"), Some(NetworkGameStatus::NGLS_ONLINE));
        assert_listing1_grfs();

        get_listing();
        self.run_step("listing2");
        assert_eq!(status_of(b"+listed"), Some(NetworkGameStatus::NGLS_ONLINE));
        assert_eq!(status_of(b"+257"), None, "257 wraps to 1 in u8");
        assert_eq!(
            status_of(b"192.0.2.1:3979"),
            None,
            "expired by empty listing"
        );
        assert_eq!(status_of(b"+unread"), None, "expired by empty listing");

        // 12. Idle timeout: 50s stays open, packet refreshes activity (so a second relative 50s
        //     step stays open), then 61s closes and fails +idle.
        let aged = steady_clock_nanoseconds() - 50 * SECOND;
        with(|c| c.last_activity = aged);
        self.pump();
        assert!(tcp::is_connected(socket()));
        self.run_step("idle-alive");
        assert!(tcp::is_connected(socket()));
        let refreshed = with(|c| c.last_activity);
        assert!(
            refreshed > aged + 40 * SECOND,
            "incoming coordinator packet must refresh last_activity"
        );
        // Second consecutive 50s advance relative to refreshed `last_activity` (would be 100s
        // old and disconnect if the packet above had not refreshed `last_activity`).
        with(|c| c.last_activity -= 50 * SECOND);
        self.pump();
        assert!(tcp::is_connected(socket()));

        network_query_server(b"+idle");
        with(|c| c.last_activity = steady_clock_nanoseconds() - 61 * SECOND);
        self.run_step("idle-close");
        self.wait_done(b"+idle", NetworkGameStatus::NGLS_OFFLINE);
        assert!(!tcp::is_connected(socket()));
    }
}

fn init_coordinator_test_world() -> &'static crate::network_frame::Services {
    // Install recording windows BEFORE `window_func::testing::bind()`, which otherwise installs
    // `NO_WINDOWS` first into the `OnceLock`.
    crate::window::installed::install(&TEST_WINDOWS);
    crate::window_func::testing::bind();

    let shared = leak(crate::services::Services {
        revision: fixture_revision,
        ..tt::SHARED
    });
    crate::services_assert::bind_test_services(shared, true);
    crate::language::testing::install_strings(&[(
        crate::table::strings::STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN,
        b"<unknown>".to_vec(),
    )]);
    let frame_services = leak(crate::network_frame::Services {
        command: leak(crate::network_command::Services {
            company: leak(crate::company::Services {
                shared,
                finance: &tt::FINANCE,
                ..tt::COMPANY
            }),
            ..tt::NETWORK_COMMAND
        }),
    });
    crate::command_post::bind(leak(crate::command_post::Services {
        command: test_command,
        ..tt::COMMAND_POST
    }));
    assert!(crate::network_core::network_core_initialize());
    crate::network::set_network_available(true);
    crate::thread::testing::observe_new_threads(wait_loop_end);
    frame_services
}

/// Full loopback integration test covering every client coordinator path from retired
/// `coordinator_protocol.py` `CLIENT_STEPS`: direct, all-fallback chain, STUN port reuse + bad
/// family/token, STUN failure, relay NEVER/ASK (with `show_network_ask_relay` + close on
/// `GC_CONNECT_FAILED`)/TURN errors & replacement & stranger, invalid codes/unknown packets,
/// disconnects on unasked/error/truncated packets, pending disconnect + sorted token reports on
/// reconnect, `get_listing()` cursor + u8 wrap + expiry, and idle timeout without wall sleeps.
#[test]
fn coordinator_client_direct_stun_turn_errors_listing_and_idle_timeout() {
    isolate_test!(isolate_test_record);

    let ask_relay = ASK_RELAY.get_or_init(|| Mutex::new(Vec::new()));
    let frame_services = init_coordinator_test_world();

    // Seed `_all_grfs` with `GRF_ID` so lookup index 3 matches and 5 / 0x10000 do not.
    let all = newgrf_config::all_grfs();
    let mut known_grf = GRFConfig::new(NativeVec::from_vec(b"offered.grf".to_vec()));
    known_grf.ident = GRFIdentifier {
        grfid: GRF_ID,
        md5sum: KNOWN_MD5,
    };
    newgrf_config::insert_grf_config(all, 0, newgrf_config::new_config(known_grf));

    let coord_listener = TcpListener::bind("127.0.0.1:0").expect("coordinator listener");
    let coord_port = coord_listener.local_addr().unwrap().port();
    let (stun_port, stun4, stun6) = bind_stun_listeners();
    let has_v6 = stun6.is_some();
    let turn_listener = TcpListener::bind("127.0.0.1:0").expect("TURN listener");
    let turn_port = turn_listener.local_addr().unwrap().port();
    let game4 = TcpListener::bind("127.0.0.1:0").expect("game v4 listener");
    let game4_addr = game4.local_addr().unwrap();
    let game6 = has_v6.then(|| TcpListener::bind("[::1]:0").expect("game v6 listener"));
    let game6_addr = game6.as_ref().map(|l| l.local_addr().unwrap());

    let refused4 = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let refused6 = has_v6.then(|| TcpListener::bind("[::1]:0").unwrap().local_addr().unwrap());

    let stun_cs_live = if has_v6 {
        format!("localhost:{stun_port}")
    } else {
        format!("127.0.0.1:{stun_port}")
    };
    let stun_cs_refused = format!("127.0.0.1:{}", refused4.port());

    crate::network_config::tests::set(
        "OTTD_COORDINATOR_CS",
        Some(&format!("127.0.0.1:{coord_port}")),
    );
    crate::network_config::tests::set("OTTD_STUN_CS", Some(&stun_cs_live));

    let (step_tx, step_rx) = std::sync::mpsc::channel::<&'static str>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<&'static str>();
    let rig = ServerRig {
        coord_listener,
        stun4,
        stun6,
        turn_listener,
        game4,
        game6,
        game4_addr,
        game6_addr,
        refused4,
        refused6,
        has_v6,
        turn_port,
        step_rx,
        done_tx,
    };
    let server_thread = std::thread::spawn(move || rig.run());

    let driver = ClientDriver {
        session: leak(Session {
            failed: not_failed,
            ..tt::SESSION
        }),
        frame_services,
        step_tx,
        done_rx,
    };
    driver.exercise_connect_and_relay(ask_relay, &stun_cs_refused, &stun_cs_live, turn_port);
    driver.exercise_errors_listing_and_idle();

    server_thread.join().expect("server thread succeeded");
    bump_loop();
    network_query::shutdown();
    shutdown();
    tcp_connect::kill_all();
    newgrf_config::clear_grf_config_list(all);
}
