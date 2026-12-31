/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Public authentication endpoints under prescribed entropy.
//!
//! `endpoints-oracle.txt` holds the pinned original's results, one section per case: `python3
//! tools/oracle-capture.py auth_endpoints` builds the endpoint program of the probe
//! `tools/migration/auth-comparison.cpp` against the original's `network_crypto.cpp` at its
//! pinned commit, and its driver `tools/auth-comparison.py` runs each of 18 cases as a server
//! and a client process.
//!
//! This test regenerates the driver's commands and replays each case in the same three pairings
//! (candidate client, candidate server, both candidates). A candidate endpoint is the probe's
//! command interpreter over the production handlers, with fixture-owned settings, password
//! request, entropy and debug functions in place of the program's globals. It calls the
//! constructors `client_new` and `server_new` themselves, which take the entropy;
//! `network-protocol-loopback` observes them with the system's. The driver always receives the original's recorded result, so every candidate is fed the original
//! peer's recorded output, never another candidate's, and each candidate result is compared with
//! the original's.
//!
//! The original's `state` also counts the calls of its password and key providers. The candidate
//! reads settings instead, so [`without_provider_calls`] takes these counts out of both.
//!
//! Not observed here: the C++ adapter class in `src/network/network_crypto.cpp` and the native
//! `Packet` facade, which the probe's candidate calls and this test does not.
//!
//! Each candidate endpoint is a boxed [`Endpoint`] the test owns and drops. The production
//! entries receive its settings, handlers and stream; `ACTIVE` names the endpoint whose command
//! runs. No reference into an endpoint is held across a production call.
#![deny(unsafe_code)]
use super::*;
use crate::network_config::COMPAT_MTU;
use std::fmt::Write as _;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

/// The probe's `SECRET_CLIENT`: bytes 32 to 63.
const SECRET_CLIENT: [u8; X25519_KEY_SIZE] = {
    let mut secret = [0; X25519_KEY_SIZE];
    let mut i = 0;
    while i < X25519_KEY_SIZE {
        secret[i] = 32 + i.to_le_bytes()[0];
        i += 1;
    }
    secret
};

/// The server's authorized key provider: none, empty, the client's key or 32 zero bytes.
#[derive(Clone, Copy, PartialEq)]
enum Keys {
    None,
    Empty,
    Valid,
    Invalid,
}

/// The driver's `low_order` and `damage`: a request with a zero server key, or one response
/// byte flipped.
#[derive(Clone, Copy)]
enum Fault {
    None,
    LowOrder,
    Damage(usize),
}

/// One driver case, with the driver's defaults.
struct Case {
    name: &'static str,
    password: Option<&'static [u8]>,
    keys: Keys,
    client_password: &'static [u8],
    methods: &'static [u8],
    success: bool,
    mask: u16,
    failures: bool,
    reentry: bool,
    fault: Fault,
}

const DEFAULT: Case = Case {
    name: "",
    password: None,
    keys: Keys::None,
    client_password: b"",
    methods: &[0],
    success: true,
    mask: 7,
    failures: false,
    reentry: false,
    fault: Fault::None,
};

const CASES: [Case; 18] = [
    Case {
        name: "no-password",
        failures: true,
        ..DEFAULT
    },
    Case {
        name: "empty-providers",
        password: Some(b""),
        keys: Keys::Empty,
        ..DEFAULT
    },
    Case {
        name: "password",
        password: Some(b"password"),
        client_password: b"password",
        methods: &[1],
        ..DEFAULT
    },
    Case {
        name: "binary-password",
        password: Some(b"a\x00b\xff"),
        client_password: b"a\x00b\xff",
        methods: &[1],
        ..DEFAULT
    },
    Case {
        name: "wrong-password",
        password: Some(b"password"),
        client_password: b"wrong",
        methods: &[1],
        success: false,
        ..DEFAULT
    },
    Case {
        name: "authorized",
        keys: Keys::Valid,
        methods: &[2],
        ..DEFAULT
    },
    Case {
        name: "unauthorized",
        keys: Keys::Invalid,
        methods: &[2],
        success: false,
        ..DEFAULT
    },
    Case {
        name: "key-before-password",
        password: Some(b"password"),
        keys: Keys::Valid,
        methods: &[2],
        ..DEFAULT
    },
    Case {
        name: "password-fallback",
        password: Some(b"password"),
        keys: Keys::Invalid,
        client_password: b"password",
        methods: &[2, 1],
        ..DEFAULT
    },
    Case {
        name: "fallback-exhausted",
        password: Some(b"password"),
        keys: Keys::Invalid,
        client_password: b"wrong",
        methods: &[2, 1],
        success: false,
        ..DEFAULT
    },
    Case {
        name: "no-supported-methods",
        password: Some(b"password"),
        keys: Keys::Valid,
        mask: 0,
        methods: &[],
        success: false,
        ..DEFAULT
    },
    Case {
        name: "only-plain-supported",
        password: Some(b"password"),
        keys: Keys::Valid,
        mask: 1,
        ..DEFAULT
    },
    Case {
        name: "only-password-supported",
        password: Some(b"password"),
        keys: Keys::Valid,
        client_password: b"password",
        mask: 2,
        methods: &[1],
        ..DEFAULT
    },
    Case {
        name: "only-key-supported",
        password: Some(b"password"),
        keys: Keys::Valid,
        mask: 4,
        methods: &[2],
        ..DEFAULT
    },
    Case {
        name: "password-reentry",
        password: Some(b"password"),
        client_password: b"password",
        methods: &[1],
        reentry: true,
        ..DEFAULT
    },
    Case {
        name: "low-order-server",
        fault: Fault::LowOrder,
        success: false,
        ..DEFAULT
    },
    Case {
        name: "damaged-response-key",
        fault: Fault::Damage(3),
        success: false,
        ..DEFAULT
    },
    Case {
        name: "damaged-response-mac",
        fault: Fault::Damage(35),
        success: false,
        ..DEFAULT
    },
];

/// The probe's `Hex`: lowercase, `-` when empty.
fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".into();
    }
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
/// The probe's `Unhex`.
fn unhex(text: &str) -> Vec<u8> {
    if text == "-" {
        return Vec::new();
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}
/// The driver's `wire`: a size-prefixed packet of type 0.
fn wire(payload: &[u8]) -> String {
    let size = u16::try_from(payload.len() + 3).unwrap().to_le_bytes();
    hex(&[&size[..], &[0], payload].concat())
}
/// `FormatArrayAsHex`, as the probe's `public` and `peer` print keys.
fn format_hex(bytes: &[u8]) -> String {
    let mut text = vec![0; bytes.len() * 2];
    crate::byte_strings::format_array_as_hex(bytes, &mut text);
    String::from_utf8(text).unwrap()
}

extern "C" fn check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    panic!("a native assertion failed");
}

/// One endpoint process: the probe's globals, handlers and stream.
struct Endpoint {
    random_sizes: Vec<usize>,
    random_seed: u8,
    logs: usize,
    asks: usize,
    replies: usize,
    last_log: Vec<u8>,
    server_password: NativeVec<u8>,
    authorized_keys: NetworkAuthorizedKeys,
    reentrant_response: String,
    reenter: bool,
    /// The probe's `PasswordRequest::reply`.
    reply: Vec<u8>,
    /// `NetworkAuthenticationPasswordRequestHandler::password`, set by `Reply`.
    password: Vec<u8>,
    client: *mut Handler,
    server: *mut Handler,
    stream: *mut Stream,
}

/// The endpoint whose command runs; `RandomBytesWithFallback` has no context argument.
/// Process-wide, as the probe's globals are; the test runs alone in its isolated process.
static ACTIVE: AtomicPtr<Endpoint> = AtomicPtr::new(null_mut());

/// The probe's `RandomBytesWithFallback`.
#[allow(
    unsafe_code,
    reason = "reads the running endpoint and records the size"
)]
fn random_bytes(data: &mut [u8]) {
    let endpoint = ACTIVE.load(Ordering::Relaxed);
    // SAFETY: The module's contract: `ACTIVE` is the running endpoint.
    unsafe {
        for (i, byte) in data.iter_mut().enumerate() {
            let value =
                usize::from((*endpoint).random_seed) + i + (*endpoint).random_sizes.len() * 31;
            *byte = value.to_le_bytes()[0];
        }
        (*endpoint).random_sizes.push(data.len());
    }
}
/// `PasswordRequest::AskUserForPassword`, `Reply` and the reentrant `SendResponse`.
#[expect(unsafe_code, reason = "replies through the endpoint and its handler")]
fn ask_password(endpoint: *mut Endpoint) {
    // SAFETY: The module's contract: a live endpoint, whose client handler is live.
    unsafe {
        (*endpoint).asks += 1;
        (*endpoint).password.clone_from(&(*endpoint).reply);
        (*endpoint).replies += 1;
        if (*endpoint).reenter {
            let mut packet = outgoing();
            let password = (*endpoint).password.clone();
            assert!(
                send_response((*endpoint).client, &raw mut packet, &password),
                "reentrant response"
            );
            (*endpoint).reentrant_response = send(&mut packet);
        }
    }
}
/// `Packet(&socket_handler, PacketType{})`.
#[allow(unsafe_code, reason = "builds a packet over the test packet table")]
fn outgoing() -> packet::State {
    // SAFETY: A fresh packet over the process-lifetime test table.
    unsafe { packet::new_outgoing(null_mut(), 0, COMPAT_MTU) }
}
/// The probe's `Wire`: prepare the packet and transfer it out.
#[allow(unsafe_code, reason = "sends a live packet's bytes")]
fn send(packet: &mut packet::State) -> String {
    // SAFETY: `packet` is live, and its data holds the `amount` bytes from `position`.
    unsafe {
        packet::prepare_to_send(packet);
        let mut out = Vec::new();
        let _ = packet::transfer_out_with_limit(
            packet,
            |data, amount| {
                out = std::slice::from_raw_parts(data, amount).to_vec();
                Ok::<_, std::convert::Infallible>(amount.cast_signed())
            },
            usize::MAX,
        );
        hex(&out)
    }
}
/// The probe's `Read`: transfer the wire in, prepare it and read its type.
#[allow(unsafe_code, reason = "fills a received packet's buffer")]
fn receive(text: &str) -> packet::State {
    let wire = unhex(text);
    let socket = crate::network_core::test_socket();
    let mut packet = packet::State::new_receive(COMPAT_MTU, wire.len(), socket);
    // SAFETY: The packet's buffer holds the wire's bytes; the test table lives for the process.
    unsafe {
        let _ = packet::transfer_in(&raw mut packet, |data, amount| {
            std::ptr::copy_nonoverlapping(wire.as_ptr(), data, amount);
            Ok::<_, std::convert::Infallible>(wire.len().cast_signed())
        });
        assert!(packet::prepare_to_read(&raw mut packet), "invalid wire");
        packet::recv_uint8(&raw mut packet);
    }
    packet
}

impl Endpoint {
    fn new() -> Self {
        Self {
            random_sizes: Vec::new(),
            random_seed: 0,
            logs: 0,
            asks: 0,
            replies: 0,
            last_log: Vec::new(),
            server_password: NativeVec::new(),
            authorized_keys: NativeVec::new(),
            reentrant_response: String::new(),
            reenter: false,
            reply: Vec::new(),
            password: Vec::new(),
            client: null_mut(),
            server: null_mut(),
            stream: null_mut(),
        }
    }
    /// `stream.reset(); server.reset(); client.reset();`
    #[allow(unsafe_code, reason = "destroys the endpoint's handlers and stream")]
    fn reset(&mut self) {
        // SAFETY: Each owner came from its constructor and is destroyed once.
        unsafe {
            if !self.stream.is_null() {
                openttd_rust_auth_stream_destroy(self.stream);
            }
            if !self.server.is_null() {
                openttd_rust_auth_handler_destroy(self.server);
            }
            if !self.client.is_null() {
                destroy_handler(self.client);
            }
        }
        (self.stream, self.server, self.client) = (null_mut(), null_mut(), null_mut());
    }
    /// The client if any, else the server, as `state` and `init-stream` choose.
    fn handler(&self) -> *mut Handler {
        if self.client.is_null() {
            self.server
        } else {
            self.client
        }
    }
    /// One command line of the probe's `main`, with its printed result.
    #[allow(
        unsafe_code,
        reason = "runs a command on this endpoint through its pointer"
    )]
    fn call(self: &mut Box<Self>, line: &str) -> String {
        let endpoint: *mut Self = &raw mut **self;
        ACTIVE.store(endpoint, Ordering::Relaxed);
        // SAFETY: `endpoint` is this live endpoint, which `run` reaches only through the pointer.
        let result = unsafe { Self::run(endpoint, line) };
        // `DebugPrint`, through the Rust debug table bound to net level 9.
        for (category, level, message) in crate::debug::tests::take() {
            let line: &[u8] = &[format!("{category}:{level}:").as_bytes(), &message].concat();
            // SAFETY: As above; no reference into the endpoint is live.
            unsafe {
                (*endpoint).logs += 1;
                (*endpoint).last_log = line.to_vec();
            }
        }
        ACTIVE.store(null_mut(), Ordering::Relaxed);
        result.trim_end().to_owned()
    }
    /// The probe's `server` and `client` commands: reset, then create the handler.
    /// # Safety
    /// As `run`.
    #[allow(
        unsafe_code,
        reason = "the command's contract and the endpoint's fields"
    )]
    unsafe fn start(this: *mut Self, server: bool, [a, b, c, d]: [&str; 4]) -> String {
        let number = |text: &str| text.parse::<u16>().expect("number");
        // SAFETY: As `run`.
        unsafe {
            (*this).reset();
            (*this).random_sizes.clear();
            (*this).logs = 0;
            (*this).asks = 0;
            (*this).replies = 0;
            (*this).last_log.clear();
            (*this).reentrant_response.clear();
            if server {
                let password = if a == "none" { Vec::new() } else { unhex(a) };
                (*this).server_password = NativeVec::from_vec(password);
                (*this).authorized_keys = if b == "none" || b == "-" {
                    NativeVec::new()
                } else {
                    NativeVec::from_vec(vec![NativeVec::from_vec(b.as_bytes().to_vec())])
                };
                (*this).random_seed = u8::try_from(number(d)).unwrap();
                let password = if a == "none" {
                    null()
                } else {
                    &raw const (*this).server_password
                };
                let authorized = if b == "none" {
                    null()
                } else {
                    &raw const (*this).authorized_keys
                };
                let mask = NetworkAuthenticationMethodMask::from_base(number(c));
                (*this).server =
                    Box::into_raw(server_new(random_bytes, password, authorized, mask));
            } else {
                (*this).random_seed = u8::try_from(number(c)).unwrap();
                (*this).reenter = d == "1";
                (*this).reply = unhex(b);
                let secret: X25519SecretKey = unhex(a).try_into().unwrap();
                (*this).client = Box::into_raw(client_new(random_bytes, &secret));
            }
        }
        "ok".into()
    }
    /// The probe's `encrypt` and `decrypt` commands on the current stream.
    /// # Safety
    /// As `run`.
    #[allow(
        unsafe_code,
        reason = "the command's contract and the endpoint's stream"
    )]
    unsafe fn crypt(this: *mut Self, encrypt: bool, a: &str, b: &str) -> String {
        // SAFETY: As `run`; the stream is live.
        unsafe {
            let mut message = unhex(a);
            let mut mac = [0; X25519_MAC_SIZE];
            let stream = (*this).stream;
            let mut ok = true;
            if encrypt {
                (*stream).encrypt(mac.as_mut_ptr(), &mut message);
            } else {
                let tag = unhex(b);
                mac[..tag.len()].copy_from_slice(&tag);
                ok = (*stream).decrypt(&mac, &mut message);
            }
            format!("{} {} {}", u8::from(ok), hex(&mac), hex(&message))
        }
    }
    /// The stream of the direction the recorded side names: 0 client to server, otherwise
    /// server to client, each through its own constructor.
    fn new_stream(handler: *const Handler, side: &str) -> *mut Stream {
        if side == "0" {
            create_client_to_server_encryption_handler(handler)
        } else {
            create_server_to_client_encryption_handler(handler)
        }
    }

    /// # Safety
    /// `this` is the active endpoint; no reference into it is held across a production call.
    #[allow(
        unsafe_code,
        reason = "the command's contract and the production entries it calls"
    )]
    unsafe fn run(this: *mut Self, line: &str) -> String {
        let mut words = line.split(' ');
        let command = words.next().unwrap();
        let [a, b, c, d] = std::array::from_fn(|_| words.next().unwrap_or(""));
        // SAFETY: The caller's contract.
        unsafe {
            match command {
                "server" | "client" => Self::start(this, command == "server", [a, b, c, d]),
                "public" => {
                    let secret: X25519SecretKey = unhex(a).try_into().unwrap();
                    format_hex(&crypto::public_key(&secret))
                }
                "request" | "response" | "nonce" => {
                    let mut packet = outgoing();
                    let mut ok = true;
                    match command {
                        "request" => {
                            openttd_rust_auth_handler_send_request((*this).server, &raw mut packet);
                        }
                        "response" => {
                            let password = (*this).password.clone();
                            ok = send_response((*this).client, &raw mut packet, &password);
                        }
                        _ => openttd_rust_auth_handler_send_enable((*this).server, &raw mut packet),
                    }
                    format!("{} {}", u8::from(ok), send(&mut packet))
                }
                "recv-request" | "recv-response" | "recv-nonce" => {
                    let mut packet = receive(a);
                    let result = match command {
                        "recv-request" => {
                            let result = receive_request((*this).client, &raw mut packet);
                            if result == RequestResult::AwaitUserInput {
                                ask_password(this);
                            }
                            result.to_underlying()
                        }
                        "recv-response" => openttd_rust_auth_handler_receive_response(
                            (*this).server,
                            &raw mut packet,
                        ),
                        _ => u8::from(receive_enable((*this).client, &raw mut packet)),
                    };
                    format!("{result} {}", packet.remaining())
                }
                "state" => {
                    let handler = (*this).handler();
                    let mut size = 0;
                    let name = openttd_rust_auth_handler_name(handler, &raw mut size);
                    let name = std::slice::from_raw_parts(name, size);
                    let sizes: String =
                        (*this)
                            .random_sizes
                            .iter()
                            .fold(String::new(), |mut text, size| {
                                let _ = write!(text, "{size},");
                                text
                            });
                    format!(
                        "{} {} {} {} {} {} {sizes}",
                        std::str::from_utf8(name).unwrap(),
                        (*handler).method().to_underlying(),
                        (*this).logs,
                        (*this).asks,
                        (*this).replies,
                        hex(&(*this).last_log),
                    )
                }
                "usable" => openttd_rust_auth_handler_can_be_used((*this).server).to_string(),
                "peer" => String::from_utf8((*(*this).server).peer_public_key()).unwrap(),
                "reentrant" => {
                    let response = &(*this).reentrant_response;
                    if response.is_empty() {
                        "-".into()
                    } else {
                        response.clone()
                    }
                }
                "init-stream" => {
                    // The new stream is created before the old one is released.
                    let stream = Self::new_stream((*this).handler(), a);
                    if !(*this).stream.is_null() {
                        openttd_rust_auth_stream_destroy((*this).stream);
                    }
                    (*this).stream = stream;
                    X25519_MAC_SIZE.to_string()
                }
                "encrypt" | "decrypt" => Self::crypt(this, command == "encrypt", a, b),
                _ => panic!("unknown command {command}"),
            }
        }
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.reset();
    }
}

/// Which endpoints of a pairing are candidates; the others replay recorded results.
#[derive(Clone, Copy)]
struct Pairing {
    name: &'static str,
    server: bool,
    client: bool,
}
const PAIRINGS: [Pairing; 3] = [
    Pairing {
        name: "reference-candidate",
        server: false,
        client: true,
    },
    Pairing {
        name: "candidate-reference",
        server: true,
        client: false,
    },
    Pairing {
        name: "candidate-candidate",
        server: true,
        client: true,
    },
];

/// The oracle without the counts of provider calls, which only a `state` has after its name, its
/// method, and its logs, requests and replies: the reads of the password, the checks for any
/// authorized key and the checks of a key.
fn without_provider_calls(oracle: &str) -> String {
    let state = |line: &str| line.starts_with("X25519-") || line.starts_with("Unknown ");
    let mut text = String::new();
    for line in oracle.lines() {
        let words: Vec<_> = line.split(' ').collect();
        let kept = if state(line) {
            [&words[..5], &words[8..]].concat().join(" ")
        } else {
            line.to_owned()
        };
        text += &kept;
        text.push('\n');
    }
    text
}

/// One pairing's run of one case: the recorded results and each call as compared.
struct Run<'a> {
    pairing: Pairing,
    recorded: &'a crate::oracle::Section<'a>,
    server: Box<Endpoint>,
    client: Box<Endpoint>,
    calls: Vec<(String, String)>,
}
impl Run<'_> {
    /// The driver's `Endpoint.call`; a recorded result stands for an original endpoint.
    fn call(&mut self, server: bool, command: &str) -> String {
        let recorded = self
            .recorded
            .case(self.calls.len())
            .expect("call beyond the recorded transcript")
            .to_owned();
        let (role, candidate) = if server {
            ("server", self.pairing.server)
        } else {
            ("client", self.pairing.client)
        };
        let actual = match (candidate, server) {
            (false, _) => recorded.clone(),
            (true, true) => self.server.call(command),
            (true, false) => self.client.call(command),
        };
        let label = format!("{} {role}: {command}", self.pairing.name);
        self.calls.push((label, actual));
        recorded
    }
    fn server(&mut self, command: &str) -> String {
        self.call(true, command)
    }
    fn client(&mut self, command: &str) -> String {
        self.call(false, command)
    }
}

/// The driver's `scenario`, with its assertions on the original's results.
fn scenario(run: &mut Run<'_>, case: &Case) {
    let secret = hex(&SECRET_CLIENT);
    let public = run.client(&format!("public {secret}"));
    let keys = match case.keys {
        Keys::None => "none".to_owned(),
        Keys::Empty => "-".to_owned(),
        Keys::Valid => public.clone(),
        Keys::Invalid => "00".repeat(32),
    };
    let password = case.password.map_or("none".to_owned(), hex);
    assert_eq!(
        run.server(&format!("server {password} {keys} {} 73", case.mask)),
        "ok"
    );
    let client_password = hex(case.client_password);
    let reentry = u8::from(case.reentry);
    assert_eq!(
        run.client(&format!("client {secret} {client_password} 191 {reentry}")),
        "ok"
    );
    assert_eq!(
        run.server("usable"),
        u8::from(!case.methods.is_empty()).to_string()
    );
    run.server("state");
    run.client("state");
    for (index, &method) in case.methods.iter().enumerate() {
        let mut request = run.server("request").split(' ').nth(1).unwrap().to_owned();
        assert_eq!(unhex(&request)[3], method);
        if case.failures {
            for unknown in [3, 255] {
                assert_eq!(
                    run.client(&format!("recv-request {}", wire(&[unknown]))),
                    "2 0"
                );
                run.client("state");
            }
            for length in [0, 55, 57] {
                let payload = [&[method][..], &vec![0; length]].concat();
                let result = run.client(&format!("recv-request {}", wire(&payload)));
                assert_eq!(result, format!("2 {length}"));
                run.client("state");
            }
        }
        if matches!(case.fault, Fault::LowOrder) {
            let mut changed = unhex(&request);
            changed[4..36].fill(0);
            request = hex(&changed);
        }
        let ready = u8::from(method != 1);
        assert_eq!(
            run.client(&format!("recv-request {request}")),
            format!("{ready} 0")
        );
        run.client("state");
        let mut response;
        if case.reentry {
            response = run.client("reentrant");
            assert_ne!(response, "-");
        } else {
            let result = run.client("response");
            let (ok, sent) = result.split_once(' ').unwrap();
            response = sent.to_owned();
            if matches!(case.fault, Fault::LowOrder) {
                assert_eq!(ok, "0");
                run.client("state");
                return;
            }
            assert_eq!(ok, "1");
        }
        if let Fault::Damage(damage) = case.fault {
            let mut changed = unhex(&response);
            changed[damage] ^= 1;
            response = hex(&changed);
        }
        let expected = if index + 1 < case.methods.len() {
            2
        } else {
            u8::from(!case.success)
        };
        assert_eq!(
            run.server(&format!("recv-response {response}")),
            format!("{expected} 0")
        );
        run.server("state");
    }
    if case.success {
        encrypted(run, case, &public);
    }
}

/// The driver's `scenario` after a successful authentication: the peer key, the
/// enable-encryption nonce and both streams.
fn encrypted(run: &mut Run<'_>, case: &Case, public: &str) {
    assert_eq!(run.server("peer"), public);
    let nonce = run.server("nonce").split(' ').nth(1).unwrap().to_owned();
    assert_eq!(run.client(&format!("recv-nonce {}", wire(b""))), "0 0");
    assert_eq!(run.client(&format!("recv-nonce {nonce}")), "1 0");
    if case.failures {
        let extended = [&unhex(&nonce)[3..], b"xyz"].concat();
        assert_eq!(
            run.client(&format!("recv-nonce {}", wire(&extended))),
            "1 3"
        );
    }
    for side in [false, true] {
        // Side 0 sends client to server; side 1 server to client.
        let command = format!("init-stream {}", u8::from(side));
        assert_eq!(run.call(side, &command), "16");
        assert_eq!(run.call(!side, &command), "16");
        for length in [0usize, 1, 8, 15, 16, 17, 63, 64, 65, 127, 256] {
            let plaintext: Vec<u8> = (0..length)
                .map(|i| (i * 17 + length).to_le_bytes()[0])
                .collect();
            let encrypted = run.call(side, &format!("encrypt {}", hex(&plaintext)));
            let [_, mac, ciphertext] =
                <[&str; 3]>::try_from(encrypted.split(' ').collect::<Vec<_>>()).unwrap();
            if case.failures {
                let mut tampered = unhex(mac);
                tampered[0] ^= 128;
                let failed = run.call(!side, &format!("decrypt {ciphertext} {}", hex(&tampered)));
                let failed: Vec<_> = failed.split(' ').collect();
                assert!(failed[0] == "0" && failed[2] == ciphertext);
            }
            let decrypted = run.call(!side, &format!("decrypt {ciphertext} {mac}"));
            let decrypted: Vec<_> = decrypted.split(' ').collect();
            assert!(decrypted[0] == "1" && decrypted[2] == hex(&plaintext));
            if case.failures {
                let again = run.call(!side, &format!("decrypt {ciphertext} {mac}"));
                assert!(again.starts_with("0 "));
            }
        }
    }
}

#[test]
fn endpoints_match_original_transcripts() {
    crate::services_assert::isolate_test!(isolate_test_check, check);
    crate::debug::tests::take();
    let oracle = without_provider_calls(include_str!("endpoints-oracle.txt"));
    let oracle = crate::oracle::parse(&oracle);
    let mut records = 0;
    for case in &CASES {
        for pairing in PAIRINGS {
            let mut run = Run {
                pairing,
                recorded: &oracle[case.name],
                server: Box::new(Endpoint::new()),
                client: Box::new(Endpoint::new()),
                calls: Vec::new(),
            };
            scenario(&mut run, case);
            let calls = std::mem::take(&mut run.calls);
            drop(run);
            records += crate::oracle::check(&oracle, case.name, calls);
        }
    }
    // The probe's `mixed_endpoint_records`: 1,696 candidate results and the 848 recorded results
    // the two single-candidate pairings compare with themselves.
    assert_eq!(records, 2_544);
}
