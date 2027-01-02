/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Transfers of this system's client from a server that the test starts on this machine.

use super::client::{network_http_initialize, network_http_uninitialize};
use super::{HttpCallback, connect, http_receive};
use crate::services_assert::isolate_test;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The redirects the client follows: `CURLOPT_MAXREDIRS`, or what `NetworkHTTPRequest::depth`
/// allows with `WinHTTP`.
const REDIRECTS: usize = if cfg!(windows) { 6 } else { 5 };

/// One request, as the server got it.
#[derive(Clone, Debug, Default)]
struct Request {
    /// The first line, without the version.
    line: String,
    /// The headers, their names in lower case.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        headers
            .find(|header| header.0 == name)
            .map(|header| header.1.as_str())
    }
}

/// Read one request; `None` when the client closes first.
fn read_request(stream: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut line = || {
        let mut text = String::new();
        stream.read_line(&mut text).ok()?;
        Some(text.trim_end().to_owned())
    };
    let mut request = Request {
        line: line()?.strip_suffix(" HTTP/1.1")?.to_owned(),
        ..Request::default()
    };
    loop {
        let header = line()?;
        let Some((name, value)) = header.split_once(": ") else {
            break;
        };
        request
            .headers
            .push((name.to_lowercase(), value.to_owned()));
    }
    let length = request
        .header("content-length")
        .map_or(0, |length| length.parse::<usize>().expect("a length"));
    request.body = vec![0; length];
    stream.read_exact(&mut request.body).ok()?;
    Some(request)
}

/// Answer one connection by the path it asks for.
fn serve(stream: TcpStream, seen: &Mutex<Vec<Request>>) {
    let mut stream = BufReader::new(stream);
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let path = request
        .line
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    seen.lock().unwrap().push(request);
    let head = |status: &str, length: usize| {
        format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {length}\r\n")
    };
    let out = stream.get_mut();
    let mut send = |text: &str| out.write_all(text.as_bytes()).and_then(|()| out.flush());
    // A client that has closed the connection already is no failure of the server's.
    let _ = match path.rsplit_once('/').expect("a path") {
        ("", "pieces") => send(&(head("200 OK", 9) + "\r\none")).and_then(|()| {
            std::thread::sleep(Duration::from_millis(50));
            send("two")?;
            std::thread::sleep(Duration::from_millis(50));
            send("six")
        }),
        ("", "stall") => send(&(head("200 OK", 100) + "\r\nstart")).and_then(|()| {
            // Until the client closes the connection.
            stream.read(&mut [0]).map(drop)
        }),
        ("", "short") => send(&(head("200 OK", 100) + "\r\n0123456789")),
        ("/redirect", left) => match left.parse::<usize>().expect("a number") {
            0 => send(&(head("200 OK", 7) + "\r\narrived")),
            left => send(&format!(
                "{}Location: /redirect/{}\r\n\r\n",
                head("302 Found", 0),
                left - 1
            )),
        },
        (_, status) => send(&(head(&format!("{status} Refused"), 5) + "\r\nerror")),
    };
}

/// A server that runs for the rest of the test's process, its port and what it was asked.
fn server() -> (u16, Arc<Mutex<Vec<Request>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = listener.local_addr().expect("its address").port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let requests = Arc::clone(&requests);
            std::thread::spawn(move || serve(stream.expect("a client"), &requests));
        }
    });
    (port, seen)
}

/// What the callback of a request was told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Told {
    body: Vec<u8>,
    /// Whether the transfer succeeded, once it has ended.
    end: Option<bool>,
}

/// A callback that keeps what it is told, on the thread of the test.
#[derive(Clone, Default)]
struct Recorder {
    told: Arc<Mutex<Told>>,
    cancelled: Arc<AtomicBool>,
}

impl HttpCallback for Recorder {
    fn on_failure(&self) {
        assert_eq!(self.told.lock().unwrap().end.replace(false), None);
    }
    fn on_receive_data(&self, data: Option<&[u8]>) {
        let mut told = self.told.lock().unwrap();
        assert_eq!(told.end, None);
        match data {
            Some(data) => told.body.extend_from_slice(data),
            None => told.end = Some(true),
        }
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Recorder {
    /// Receive, as the game's loop does, until `done`.
    fn receive_until(&self, done: impl Fn(&Told) -> bool) -> Told {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            http_receive();
            let told = self.told.lock().unwrap().clone();
            if done(&told) {
                return told;
            }
            assert!(Instant::now() < deadline, "the transfer hangs: {told:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Start a request for `path` with `data`.
fn start(port: u16, path: &str, data: &[u8]) -> Recorder {
    let recorder = Recorder::default();
    connect(
        format!("http://127.0.0.1:{port}{path}").as_bytes(),
        Box::new(recorder.clone()),
        data.to_vec(),
    );
    recorder
}

/// Whether the transfer of `path` succeeds, and the body that arrives.
fn transfer(port: u16, path: &str, data: &[u8]) -> (bool, Vec<u8>) {
    let told = start(port, path, data).receive_until(|told| told.end.is_some());
    (told.end == Some(true), told.body)
}

/// Bind what the worker thread of the libcurl client asks of the shared table, then start.
fn initialize() {
    crate::services_assert::bind_test_services(&crate::test_tables::SHARED, true);
    network_http_initialize(b"test-revision");
}

#[test]
fn transfers_arrive_in_pieces_with_the_content_type_of_their_data() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, seen) = server();
    let expected = (true, b"onetwosix".to_vec());
    let json = b"{\"key\": 1}";
    for (data, line, content_type) in [
        (&b""[..], "GET /pieces", None),
        (
            &b"1\n2\n"[..],
            "POST /pieces",
            Some("application/x-www-form-urlencoded"),
        ),
        (json, "POST /pieces", Some("application/json")),
    ] {
        assert_eq!(transfer(port, "/pieces", data), expected);
        let request = seen.lock().unwrap().pop().expect("the request");
        assert_eq!(request.line, line);
        assert_eq!(request.header("content-type"), content_type);
        assert_eq!(request.header("user-agent"), Some("OpenTTD/test-revision"));
        assert_eq!(request.body, data);
    }
    network_http_uninitialize();
}

#[test]
fn redirects_are_followed_up_to_the_clients_limit() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, seen) = server();
    let path = |redirects: usize| format!("/redirect/{redirects}");
    assert_eq!(
        transfer(port, &path(REDIRECTS), b""),
        (true, b"arrived".to_vec())
    );
    assert_eq!(seen.lock().unwrap().len(), REDIRECTS + 1);
    let (succeeded, body) = transfer(port, &path(REDIRECTS + 1), b"");
    assert!(!succeeded);
    assert_eq!(body, b"");
    network_http_uninitialize();
}

/// An error of the server and one of the connection both fail, without a body; the next request
/// is served all the same.
#[test]
fn errors_fail_without_a_body() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, _) = server();
    let closed = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    for (port, path) in [
        (port, "/404"),
        (port, "/429"),
        (port, "/500"),
        (closed, "/404"),
    ] {
        assert_eq!(transfer(port, path, b""), (false, Vec::new()), "{path}");
    }
    assert!(transfer(port, "/pieces", b"").0);
    network_http_uninitialize();
}

#[test]
fn a_stalled_transfer_ends_when_the_game_cancels_it() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, _) = server();
    let recorder = start(port, "/stall", b"");
    recorder.receive_until(|told| told.body == b"start");
    recorder.cancelled.store(true, Ordering::SeqCst);
    let told = recorder.receive_until(|told| told.end.is_some());
    assert_eq!(told.end, Some(false));
    assert!(transfer(port, "/pieces", b"").0);
    network_http_uninitialize();
}

/// Shutting down waits for no transfer. Its callback gets no more data; libcurl's may still hear
/// that it failed, when the worker sees the end before the last queue is handled.
#[test]
fn shutdown_ends_a_transfer_without_more_data() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, _) = server();
    let recorder = start(port, "/stall", b"");
    let told = recorder.receive_until(|told| told.body == b"start");
    let start = Instant::now();
    network_http_uninitialize();
    assert!(start.elapsed() < Duration::from_secs(10));
    let after = recorder.told.lock().unwrap().clone();
    assert_eq!(after.body, told.body);
    assert!(after.end.is_none() || (!cfg!(windows) && after.end == Some(false)));
}

/// A response whose server closes after fewer bytes than `Content-Length` fails after delivering
/// the partial bytes (replaces retired `/fetch/short` probe).
#[test]
fn a_short_body_fails_after_the_received_bytes() {
    isolate_test!(isolate_test_record);
    initialize();
    let (port, _) = server();
    // libcurl rejects a truncated Content-Length body (`CURLE_PARTIAL_FILE`); WinHTTP reports EOF
    // (`WinHttpQueryDataAvailable` -> 0 bytes) as completion in OpenTTD 15.3's `http_winhttp.cpp`.
    assert_eq!(
        transfer(port, "/short", b""),
        (cfg!(windows), b"0123456789".to_vec())
    );
    network_http_uninitialize();
}

/// #1016 resolver barrier for `network_content` HTTP stall test.
static STALL_RESOLVE_GATE: (Mutex<u64>, std::sync::Condvar) =
    (Mutex::new(0), std::sync::Condvar::new());
static STALL_EVENTS: std::sync::OnceLock<Mutex<Vec<(u32, i32)>>> = std::sync::OnceLock::new();
static STALL_RECEIVED_INFO: AtomicBool = AtomicBool::new(false);
static STALL_RECEIVED_POST_CANCEL_INFO: AtomicBool = AtomicBool::new(false);
static STALL_DISCONNECTED: AtomicBool = AtomicBool::new(false);

fn wait_stall_loop_end(name: &'static str) {
    if name == "ottd:resolve" {
        let (lock, cvar) = &STALL_RESOLVE_GATE;
        let guard = lock.lock().unwrap();
        let entered = *guard;
        let _ = cvar.wait_timeout_while(guard, Duration::from_secs(2), |n| *n <= entered);
    }
}

fn bump_stall_loop() {
    let (lock, cvar) = &STALL_RESOLVE_GATE;
    *lock.lock().unwrap() += 1;
    cvar.notify_all();
}

extern "C" fn content_test_revision() -> *const crate::rev::RevisionVariables {
    crate::test_kit::leak(crate::rev::RevisionVariables {
        build_date: crate::services::ByteSpan::EMPTY,
        content_version: crate::services::ByteSpan::of(b"15.3"),
        newgrf_version: 0,
        revision: crate::services::ByteSpan::of(b"15.3"),
        revision_hash: crate::services::ByteSpan::EMPTY,
        revision_modified: 0,
        revision_year: crate::services::ByteSpan::EMPTY,
        revision_tagged: 1,
    })
}

fn spawn_stall_content_server(listener: TcpListener, fallback_seen: Arc<AtomicBool>) {
    use crate::tcp_content_type::{ContentType, PacketContentType};
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut header = [0u8; 3];
            while stream.read_exact(&mut header).is_ok() {
                let len = usize::from(u16::from_le_bytes([header[0], header[1]]));
                let kind = header[2];
                let mut payload = vec![0u8; len.saturating_sub(3)];
                if stream.read_exact(&mut payload).is_err() {
                    break;
                }
                if kind == PacketContentType::PACKET_CONTENT_CLIENT_INFO_LIST.to_underlying() {
                    let is_post_cancel = payload.first().copied()
                        == Some(ContentType::CONTENT_TYPE_HEIGHTMAP.to_underlying());
                    let (kind_byte, id, size, name, md5): (u8, u32, u32, &[u8], [u8; 16]) =
                        if is_post_cancel {
                            (
                                ContentType::CONTENT_TYPE_HEIGHTMAP.to_underlying(),
                                124,
                                64,
                                b"s124\x001.0\0\0\0",
                                [0x22u8; 16],
                            )
                        } else {
                            (
                                ContentType::CONTENT_TYPE_SCENARIO.to_underlying(),
                                123,
                                2048,
                                b"s123\x001.0\0\0\0",
                                [0x11u8; 16],
                            )
                        };
                    let mut body = vec![kind_byte];
                    body.extend_from_slice(&id.to_le_bytes());
                    body.extend_from_slice(&size.to_le_bytes());
                    body.extend_from_slice(name);
                    body.extend_from_slice(&id.to_le_bytes());
                    body.extend_from_slice(&md5);
                    body.extend_from_slice(&[0, 0]);
                    let pkt_size = u16::try_from(body.len() + 3).unwrap();
                    let mut pkt = Vec::with_capacity(usize::from(pkt_size));
                    pkt.extend_from_slice(&pkt_size.to_le_bytes());
                    pkt.push(PacketContentType::PACKET_CONTENT_SERVER_INFO.to_underlying());
                    pkt.extend_from_slice(&body);
                    let _ = stream.write_all(&pkt);
                } else if kind == PacketContentType::PACKET_CONTENT_CLIENT_CONTENT.to_underlying() {
                    fallback_seen.store(true, Ordering::SeqCst);
                }
            }
        }
    });
}

fn spawn_stall_mirror_server(listener: TcpListener, mirror_port: u16) {
    use crate::tcp_content_type::ContentType;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let Some(req) = read_request(&mut reader) else {
                    return;
                };
                let path = req.line.split(' ').nth(1).unwrap_or_default().to_owned();
                let out = reader.get_mut();
                if path == "/mirror" {
                    let body = format!(
                        "123,{},2048,http://127.0.0.1:{mirror_port}/files/stall/s123.tar.gz\n",
                        ContentType::CONTENT_TYPE_SCENARIO.to_underlying()
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = out.write_all(resp.as_bytes()).and_then(|()| out.flush());
                } else if path == "/files/stall/s123.tar.gz" {
                    let head =
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2048\r\n\r\n";
                    let _ = out
                        .write_all(head.as_bytes())
                        .and_then(|()| out.write_all(&[b'A'; 512]))
                        .and_then(|()| out.flush());
                    let _ = reader.read(&mut [0u8; 1]);
                } else if path == "/pieces" {
                    let _ = out
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 9\r\n\r\nonetwosix",
                        )
                        .and_then(|()| out.flush());
                }
            });
        }
    });
}

#[expect(unsafe_code, reason = "reads ContentInfo callback pointers")]
fn stall_content_callbacks() -> &'static crate::network_content::ContentWindowCallbacks {
    crate::test_kit::leak(crate::network_content::ContentWindowCallbacks {
        on_receive_content_info: |_, ci| {
            // SAFETY: Live ContentInfo pointer supplied by `network_content`.
            match unsafe { (*ci).id } {
                123 => STALL_RECEIVED_INFO.store(true, Ordering::SeqCst),
                124 => STALL_RECEIVED_POST_CANCEL_INFO.store(true, Ordering::SeqCst),
                _ => {}
            }
        },
        on_download_progress: |_, ci, bytes| {
            // SAFETY: Live ContentInfo pointer supplied by `network_content`.
            let id = unsafe { (*ci).id };
            STALL_EVENTS
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .push((id, bytes));
        },
        on_disconnect: |_| STALL_DISCONNECTED.store(true, Ordering::SeqCst),
        ..crate::network_content::ContentWindowCallbacks::EMPTY
    })
}

/// Cancelling a stalled `network_content` HTTP download mid-stream invokes `before_download()`,
/// writes bytes to the autodownload archive, emits positive progress, and on `cancel()` emits the
/// `-1` failure progress marker without falling back to TCP content transfer, leaving HTTP
/// transfers healthy afterwards (replaces retired content `123` stall+cancel probe; runs without
/// `zlib`).
#[test]
fn a_stalled_content_http_download_reports_progress_failure_and_recovers() {
    use crate::fileio_func::fixture::{TestSearchPaths, set_autodownload_dir};
    use crate::network_content::{
        self, add_window_callback, cancel, download_selected_content_with,
        request_content_list_type, select,
    };
    use crate::tcp_content_type::{ContentID, ContentType};
    use crate::test_kit::TestDir;
    use crate::window_gui::WindowRef;

    isolate_test!(isolate_test_record);

    let events = STALL_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    let cbs = stall_content_callbacks();

    let shared = crate::test_kit::leak(crate::services::Services {
        revision: content_test_revision,
        ..crate::test_tables::SHARED
    });
    crate::services_assert::bind_test_services(shared, true);
    assert!(crate::network_core::network_core_initialize());
    crate::window_func::testing::bind();
    crate::thread::testing::observe_new_threads(wait_stall_loop_end);
    network_http_initialize(b"test-revision");

    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    std::fs::create_dir_all(dir.path().join("scenario")).expect("scenario subdir");
    set_autodownload_dir(dir.path());

    let content_listener = TcpListener::bind("127.0.0.1:0").expect("content listener");
    let content_port = content_listener.local_addr().unwrap().port();
    let mirror_listener = TcpListener::bind("127.0.0.1:0").expect("mirror listener");
    let mirror_port = mirror_listener.local_addr().unwrap().port();

    crate::network_config::tests::set(
        "OTTD_CONTENT_SERVER_CS",
        Some(&format!("127.0.0.1:{content_port}")),
    );
    crate::network_config::tests::set(
        "OTTD_CONTENT_MIRROR_URI",
        Some(&format!("http://127.0.0.1:{mirror_port}/mirror")),
    );

    let fallback_requested = Arc::new(AtomicBool::new(false));
    spawn_stall_content_server(content_listener, Arc::clone(&fallback_requested));
    spawn_stall_mirror_server(mirror_listener, mirror_port);

    add_window_callback(WindowRef::new(std::ptr::NonNull::dangling().as_ptr()), cbs);
    request_content_list_type(ContentType::CONTENT_TYPE_SCENARIO);

    let wait_until = |label: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {label}");
            assert!(
                crate::tcp_connect::check_callbacks(
                    &crate::test_tables::SESSION,
                    std::ptr::null_mut()
                )
                .is_ok()
            );
            bump_stall_loop();
            network_content::send_receive();
            http_receive();
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    wait_until("content info 123", &|| {
        STALL_RECEIVED_INFO.load(Ordering::SeqCst)
    });

    select(ContentID::from_base(123));
    let mut totals = (0, 0);
    download_selected_content_with(false, |files, bytes| totals = (files, bytes));
    assert_eq!(totals, (1, 2048));

    wait_until("positive HTTP progress", &|| {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|&(id, b)| id == 123 && b > 0)
    });
    assert!(dir.path().join("scenario/s123.tar.gz").exists());

    cancel();
    wait_until("-1 cancel progress", &|| {
        events.lock().unwrap().contains(&(123, -1))
    });
    assert!(STALL_DISCONNECTED.load(Ordering::SeqCst));
    // Pump the content TCP connection through a bounded follow-up exchange so any unintended
    // TCP fallback (`CLIENT_CONTENT`) queued by `OnFailure` is flushed and observed.
    request_content_list_type(ContentType::CONTENT_TYPE_HEIGHTMAP);
    wait_until("post-cancel content info 124", &|| {
        STALL_RECEIVED_POST_CANCEL_INFO.load(Ordering::SeqCst)
    });
    assert!(!fallback_requested.load(Ordering::SeqCst));
    assert_eq!(
        transfer(mirror_port, "/pieces", b""),
        (true, b"onetwosix".to_vec())
    );

    bump_stall_loop();
    network_content::shutdown();
    crate::tcp_connect::kill_all();
    network_http_uninitialize();
}
