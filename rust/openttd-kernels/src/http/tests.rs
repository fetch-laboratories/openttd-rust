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
    let table = crate::services::Services {
        init_thread: crate::test_tables::noop1,
        ..crate::test_tables::SHARED
    };
    crate::services_assert::bind_test_services(&table, true);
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
