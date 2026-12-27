/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of a request's lifetime with `WinHTTP`.

use super::{
    HTTP_REQUESTS, NEW_HTTP_REQUESTS, connect, http_receive, network_http_initialize, widen,
};
use crate::debug::lock;
use crate::http::HttpCallback;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A callback that cancels its request at once.
struct Cancels;
impl HttpCallback for Cancels {
    fn on_failure(&self) {}
    fn on_receive_data(&self, _: Option<&[u8]>) {}
    fn is_cancelled(&self) -> bool {
        true
    }
}

/// The system's context keeps a request that the game has removed, and gives it back with the
/// handle's last callback.
#[test]
fn a_request_lives_until_the_system_has_closed_its_handle() {
    network_http_initialize(b"test");
    // Nobody accepts, so the request waits for its answer.
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = listener.local_addr().expect("its address").port();
    let uri = format!("http://127.0.0.1:{port}/").into_bytes();
    connect(&uri, Box::new(Cancels), Vec::new());
    let request = Arc::clone(&lock(&NEW_HTTP_REQUESTS)[0]);
    // This one, the list's and the system's.
    assert_eq!(Arc::strong_count(&request), 3);

    let deadline = Instant::now() + Duration::from_secs(30);
    http_receive();
    while !lock(&HTTP_REQUESTS).is_empty() {
        assert!(Instant::now() < deadline, "the request is not removed");
        http_receive();
    }
    while Arc::strong_count(&request) != 1 {
        assert!(Instant::now() < deadline, "the system keeps the request");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// `std::wstring(uri.begin(), uri.end())`: a `char` has a sign.
#[test]
fn text_is_widened_byte_by_byte() {
    assert_eq!(widen(b"a\x7F\x80\xFF"), [0x61, 0x7F, 0xFF80, 0xFFFF, 0]);
}
