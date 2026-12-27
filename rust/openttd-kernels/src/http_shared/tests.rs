/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the queue between a client's thread and the game's.

use super::HttpCallbacks;
use crate::http::HttpCallback;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What ran, in order; the threads of a test share it.
static EVENTS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static CALLBACKS: HttpCallbacks = HttpCallbacks::new();

fn event(event: &'static str) {
    EVENTS.lock().unwrap().push(event);
}

/// A callback that takes its time, so that a worker woken too early is seen.
struct Slow;
impl HttpCallback for Slow {
    fn on_failure(&self) {
        event("failure");
    }
    fn on_receive_data(&self, data: Option<&[u8]>) {
        event("begin");
        std::thread::sleep(Duration::from_millis(50));
        event(if data.is_some() { "data" } else { "end" });
    }
    fn is_cancelled(&self) -> bool {
        event("cancelled?");
        true
    }
}

/// The worker waits until the game has handled the queue, not only until it has taken it; and
/// whether the game cancels is read before that.
#[test]
fn a_waiting_worker_wakes_after_the_callbacks_have_run() {
    let callback = CALLBACKS.add(Box::new(Slow));
    assert!(callback.is_queue_empty());
    callback.on_receive_data(Some(vec![1]));
    callback.on_receive_data(None);
    callback.on_failure();
    assert!(!callback.is_queue_empty());
    let worker = std::thread::spawn({
        let callback = Arc::clone(&callback);
        move || {
            callback.wait_till_empty_or_condition(|| false);
            event("worker");
            CALLBACKS.remove(&callback);
        }
    });
    assert!(!callback.cancelled.load(Ordering::SeqCst));
    CALLBACKS.handle_queues();
    assert!(callback.cancelled.load(Ordering::SeqCst));
    worker.join().unwrap();
    assert_eq!(
        std::mem::take(&mut *EVENTS.lock().unwrap()),
        [
            "cancelled?",
            "begin",
            "data",
            "begin",
            "end",
            "failure",
            "worker"
        ]
    );
    // The callback of a request that is done is not asked again.
    CALLBACKS.handle_queues();
    assert!(EVENTS.lock().unwrap().is_empty());
}

/// A worker whose condition holds does not wait for the queue.
#[test]
fn a_worker_that_has_to_end_does_not_wait() {
    let callback = CALLBACKS.add(Box::new(Slow));
    callback.on_failure();
    callback.wait_till_empty_or_condition(|| true);
    assert!(!callback.is_queue_empty());
}

/// A callback that starts another request.
struct Starts;
impl HttpCallback for Starts {
    fn on_failure(&self) {
        static STARTED: AtomicBool = AtomicBool::new(false);
        assert!(!STARTED.swap(true, Ordering::SeqCst));
        CALLBACKS.add(Box::new(Slow)).on_failure();
    }
    fn on_receive_data(&self, _: Option<&[u8]>) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

#[test]
fn a_request_started_by_a_callback_is_served_by_the_next_call() {
    CALLBACKS.add(Box::new(Starts)).on_failure();
    CALLBACKS.handle_queues();
    assert!(EVENTS.lock().unwrap().is_empty());
    CALLBACKS.handle_queues();
    assert_eq!(*EVENTS.lock().unwrap(), ["cancelled?", "failure"]);
}
