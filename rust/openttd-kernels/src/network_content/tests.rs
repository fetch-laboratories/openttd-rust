/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Unit and loopback integration tests for `network_content.rs` (replacing the retired C++
//! content-client fixture probes).

use super::*;
use crate::base_media_base::Set as _;
use crate::base_media_sounds::SoundsSet;
use crate::fileio_func::fixture::{TestSearchPaths, set_autodownload_dir};
use crate::rev::RevisionVariables;
use crate::script_config;
use crate::services::ByteSpan;
use crate::services_assert::isolate_test;
use crate::test_kit::{TestDir, leak};
use crate::test_tables as tt;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MD5: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
const NULL_SOUNDS: u32 = u32::from_le_bytes(*b"NULL");

fn line(text: &[u8]) -> Line<'_> {
    Line {
        src: text,
        position: 0,
    }
}

#[test]
fn response_line_reads_follow_string_consumer() {
    let mut l = line(b"12,3,40,http://h/a/b.tar.gz");
    assert_eq!(l.read_integer(32), 12);
    assert!(l.read_if(b","));
    assert_eq!(l.read_integer(32), 3);
    assert!(l.read_if(b","));
    assert_eq!(l.read_integer(32), 40);
    assert!(l.read_if(b","));
    assert_eq!(l.left(), b"http://h/a/b.tar.gz");
    l.skip_until(b'/');
    assert!(l.read_if(b"/"));
    assert_eq!(l.read_until(b'/'), b"");
    assert!(l.read_if(b"/"));
    assert_eq!(l.read_until(b'/'), b"h");
}

#[test]
fn id_packets_split_at_the_original_capacity() {
    assert_eq!(MAX_CONTENT_IDS_PER_PACKET, 8190);
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Connect(bool),
    Disconnect,
    Info(u32),
    Progress(u32, i32),
    Complete(u32),
}

fn wire_packet(kind: PacketContentType, payload: &[u8]) -> Vec<u8> {
    let size = u16::try_from(payload.len() + 3).unwrap();
    let mut out = Vec::with_capacity(usize::from(size));
    out.extend_from_slice(&size.to_le_bytes());
    out.push(kind.to_underlying());
    out.extend_from_slice(payload);
    out
}

struct WireInfo<'a> {
    kind: ContentType,
    cid: u32,
    size: u32,
    name: &'a [u8],
    version: &'a [u8],
    url: &'a [u8],
    desc: &'a [u8],
    uid: u32,
    md5: [u8; 16],
    deps: &'a [u32],
    tags: &'a [&'a [u8]],
}

impl Default for WireInfo<'static> {
    fn default() -> Self {
        Self {
            kind: ContentType::CONTENT_TYPE_AI,
            cid: 0,
            size: 0,
            name: b"",
            version: b"1.0",
            url: b"",
            desc: b"",
            uid: 0,
            md5: MD5,
            deps: &[],
            tags: &[],
        }
    }
}

fn info_packet(item: &WireInfo<'_>) -> Vec<u8> {
    let mut body = Vec::new();
    body.push(item.kind.to_underlying());
    body.extend_from_slice(&item.cid.to_le_bytes());
    body.extend_from_slice(&item.size.to_le_bytes());
    body.extend_from_slice(item.name);
    body.push(0);
    body.extend_from_slice(item.version);
    body.push(0);
    body.extend_from_slice(item.url);
    body.push(0);
    body.extend_from_slice(item.desc);
    body.push(0);
    body.extend_from_slice(&item.uid.to_le_bytes());
    body.extend_from_slice(&item.md5);
    body.push(u8::try_from(item.deps.len()).unwrap());
    for &dep in item.deps {
        body.extend_from_slice(&dep.to_le_bytes());
    }
    body.push(u8::try_from(item.tags.len()).unwrap());
    for &tag in item.tags {
        body.extend_from_slice(tag);
        body.push(0);
    }
    wire_packet(PacketContentType::PACKET_CONTENT_SERVER_INFO, &body)
}

fn content_header_packet(kind: ContentType, cid: u32, size: u32, filename: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.push(kind.to_underlying());
    body.extend_from_slice(&cid.to_le_bytes());
    body.extend_from_slice(&size.to_le_bytes());
    body.extend_from_slice(filename);
    body.push(0);
    wire_packet(PacketContentType::PACKET_CONTENT_SERVER_CONTENT, &body)
}

fn content_data_packet(chunk: &[u8]) -> Vec<u8> {
    wire_packet(PacketContentType::PACKET_CONTENT_SERVER_CONTENT, chunk)
}

fn ai_list_reply() -> Vec<u8> {
    let long_name = [b'g'; 40];
    let items = [
        WireInfo {
            cid: 100,
            size: 1000,
            name: b"alpha",
            uid: 0x41,
            deps: &[101, 102],
            tags: &[b"x", b"y"],
            ..WireInfo::default()
        },
        WireInfo {
            cid: 101,
            size: 500,
            name: b"beta",
            uid: 0x42,
            deps: &[103],
            ..WireInfo::default()
        },
        WireInfo {
            cid: 102,
            size: 200,
            name: &long_name,
            desc: b"line\r\nnext\xff",
            uid: 0x43,
            ..WireInfo::default()
        },
        WireInfo {
            cid: 104,
            size: 300,
            name: b"delta",
            url: b"https://example.invalid/d",
            uid: 0x44,
            deps: &[100],
            ..WireInfo::default()
        },
        WireInfo {
            cid: 105,
            size: 0,
            name: b"missing",
            uid: 0x45,
            ..WireInfo::default()
        },
    ];
    items.iter().flat_map(info_packet).collect()
}

fn sounds_list_reply() -> Vec<u8> {
    let items = [
        WireInfo {
            kind: ContentType::CONTENT_TYPE_BASE_SOUNDS,
            cid: 150,
            size: 10,
            name: b"here",
            uid: NULL_SOUNDS,
            md5: [0; 16],
            ..WireInfo::default()
        },
        WireInfo {
            kind: ContentType::CONTENT_TYPE_BASE_SOUNDS,
            cid: 151,
            size: 10,
            name: b"newer",
            uid: NULL_SOUNDS,
            ..WireInfo::default()
        },
        WireInfo {
            kind: ContentType::CONTENT_TYPE_BASE_SOUNDS,
            cid: 152,
            size: 0,
            name: b"gone",
            uid: 0x99,
            ..WireInfo::default()
        },
    ];
    items.iter().flat_map(info_packet).collect()
}

fn id_list_reply(payload: &[u8]) -> Vec<u8> {
    let mut reply = Vec::new();
    let count = usize::from(u16::from_le_bytes([payload[0], payload[1]]));
    for i in 0..count {
        let off = 2 + i * 4;
        let id = u32::from_le_bytes([
            payload[off],
            payload[off + 1],
            payload[off + 2],
            payload[off + 3],
        ]);
        match id {
            103 => reply.extend(info_packet(&WireInfo {
                cid: 103,
                size: 100,
                name: b"leaf",
                uid: 0x46,
                ..WireInfo::default()
            })),
            100 => reply.extend(info_packet(&WireInfo {
                cid: 100,
                size: 1000,
                version: b"2.0",
                uid: 0x41,
                deps: &[101, 102],
                ..WireInfo::default()
            })),
            _ => {}
        }
    }
    reply
}

fn expected_extid_md5_payload() -> Vec<u8> {
    let mut out = vec![2, ContentType::CONTENT_TYPE_AI.to_underlying()];
    out.extend_from_slice(&0x4141_u32.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    out.push(ContentType::CONTENT_TYPE_AI.to_underlying());
    out.extend_from_slice(&0x41_u32.to_le_bytes());
    out.extend_from_slice(&MD5);
    out
}

fn expected_extid_payload() -> Vec<u8> {
    let mut out = vec![1, ContentType::CONTENT_TYPE_AI.to_underlying()];
    out.extend_from_slice(&0x4141_u32.to_le_bytes());
    out
}

fn reply_for_request(
    kind: PacketContentType,
    payload: &[u8],
    extid_requests: &Mutex<Vec<(PacketContentType, Vec<u8>)>>,
) -> Vec<u8> {
    let mut reply = Vec::new();
    match kind {
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_LIST => {
            match ContentType::from_underlying(payload[0]) {
                ContentType::CONTENT_TYPE_AI => reply.extend(ai_list_reply()),
                ContentType::CONTENT_TYPE_BASE_SOUNDS => reply.extend(sounds_list_reply()),
                ContentType::CONTENT_TYPE_SCENARIO => reply.extend(info_packet(&WireInfo {
                    kind: ContentType::CONTENT_TYPE_SCENARIO,
                    cid: 128,
                    size: 1000,
                    name: b"s128",
                    uid: 128,
                    ..WireInfo::default()
                })),
                _ => {}
            }
        }
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_ID => reply.extend(id_list_reply(payload)),
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID_MD5 => {
            extid_requests
                .lock()
                .unwrap()
                .push((kind, payload.to_vec()));
            if payload == expected_extid_md5_payload() {
                reply.extend(info_packet(&WireInfo {
                    cid: 110,
                    size: 50,
                    name: b"ext-md5",
                    uid: 0x4141,
                    md5: [0; 16],
                    ..WireInfo::default()
                }));
            }
        }
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID => {
            extid_requests
                .lock()
                .unwrap()
                .push((kind, payload.to_vec()));
            if payload == expected_extid_payload() {
                reply.extend(info_packet(&WireInfo {
                    cid: 111,
                    size: 60,
                    name: b"ext-any",
                    uid: 0x4141,
                    md5: [0x22; 16],
                    ..WireInfo::default()
                }));
            }
        }
        PacketContentType::PACKET_CONTENT_CLIENT_CONTENT => {
            reply.extend(content_header_packet(
                ContentType::CONTENT_TYPE_SCENARIO,
                128,
                1000,
                b"s128",
            ));
            reply.extend(content_data_packet(&[0x55; 100]));
        }
        _ => {}
    }
    reply
}

type ExtIdLog = std::sync::Arc<Mutex<Vec<(PacketContentType, Vec<u8>)>>>;

fn spawn_content_server() -> (u16, ExtIdLog) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("content server listener");
    let port = listener.local_addr().unwrap().port();
    let extid_requests = std::sync::Arc::new(Mutex::new(Vec::new()));
    let recorded = std::sync::Arc::clone(&extid_requests);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
            let mut hdr = [0u8; 3];
            while stream.read_exact(&mut hdr).is_ok() {
                let len = usize::from(u16::from_le_bytes([hdr[0], hdr[1]]));
                let kind = PacketContentType::from_underlying(hdr[2]);
                let mut payload = vec![0u8; len.saturating_sub(3)];
                if stream.read_exact(&mut payload).is_err() {
                    break;
                }
                let reply = reply_for_request(kind, &payload, &recorded);
                if !reply.is_empty() && stream.write_all(&reply).is_err() {
                    break;
                }
            }
        }
    });
    (port, extid_requests)
}

static RESOLVE_GATE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
static EVENTS: OnceLock<Mutex<Vec<Event>>> = OnceLock::new();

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

extern "C" fn test_revision() -> *const RevisionVariables {
    leak(RevisionVariables {
        build_date: ByteSpan::EMPTY,
        content_version: ByteSpan::of(b"15.3"),
        newgrf_version: 0,
        revision: ByteSpan::of(b"15.3"),
        revision_hash: ByteSpan::EMPTY,
        revision_modified: 0,
        revision_year: ByteSpan::EMPTY,
        revision_tagged: 1,
    })
}

fn pump_content() {
    assert!(tcp_connect::check_callbacks(&tt::SESSION, std::ptr::null_mut()).is_ok());
    bump_loop();
    send_receive();
}

fn wait_for_event(events: &Mutex<Vec<Event>>, label: &str, pred: &dyn Fn(&[Event]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if pred(&events.lock().unwrap()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {label}; events={:?}",
            events.lock().unwrap()
        );
        pump_content();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn assert_selection_and_dependencies(events: &Mutex<Vec<Event>>) {
    let ids: Vec<u32> = with_infos(|list| list.iter().map(|&ci| info(ci).id).collect());
    assert_eq!(ids, [100, 101, 102, 104]);
    let ci_102 = info(get_content(ContentID::from_base(102)));
    assert_eq!(ci_102.name.len(), NETWORK_CONTENT_NAME_LENGTH - 1);
    assert_eq!(ci_102.description.as_slice(), b"line\nnext");

    // Selecting 100 autoselects 101 & 102 and queues unknown dependency 103.
    select(ContentID::from_base(100));
    assert_eq!(
        info(get_content(ContentID::from_base(100))).state(),
        ContentInfoState::Selected
    );
    assert_eq!(
        info(get_content(ContentID::from_base(101))).state(),
        ContentInfoState::Autoselected
    );
    assert_eq!(
        info(get_content(ContentID::from_base(102))).state(),
        ContentInfoState::Autoselected
    );
    with(|c| c.last_activity = steady_clock_nanoseconds() - 500_000_000);
    request_queued_content_info();
    wait_for_event(events, "dep 103", &|ev| ev.contains(&Event::Info(103)));
    for cid in [100, 101, 102, 103] {
        assert_eq!(
            info(get_content(ContentID::from_base(cid))).state(),
            ContentInfoState::Unselected,
            "after dep 103 arrives, cid {cid}"
        );
    }

    let tree_ids = |cid: u32| -> Vec<u32> {
        reverse_lookup_tree_dependency_const(get_content(ContentID::from_base(cid)))
            .into_iter()
            .map(|p| info(p).id)
            .collect()
    };
    assert_eq!(tree_ids(103), [103, 101, 100, 104]);
    assert_eq!(tree_ids(100), [100, 104]);

    select(ContentID::from_base(104));
    assert_eq!(
        info(get_content(ContentID::from_base(104))).state(),
        ContentInfoState::Selected
    );
    for cid in [100, 101, 102, 103] {
        assert_eq!(
            info(get_content(ContentID::from_base(cid))).state(),
            ContentInfoState::Autoselected
        );
    }
    unselect(ContentID::from_base(100));
    for cid in [100, 101, 102, 103, 104] {
        assert_eq!(
            info(get_content(ContentID::from_base(cid))).state(),
            ContentInfoState::Unselected
        );
    }

    toggle_selected_state(get_content(ContentID::from_base(102)));
    assert_eq!(
        info(get_content(ContentID::from_base(102))).state(),
        ContentInfoState::Selected
    );
    toggle_selected_state(get_content(ContentID::from_base(102)));
    assert_eq!(
        info(get_content(ContentID::from_base(102))).state(),
        ContentInfoState::Unselected
    );
    select_all();
    assert!(with_infos(|list| list
        .iter()
        .all(|&p| info(p).is_selected())));
    unselect_all();
    assert!(with_infos(|list| list
        .iter()
        .all(|&p| info(p).state() == ContentInfoState::Unselected)));
}

fn assert_extid_pointer_stability_sounds_and_fallback_cancel(
    events: &Mutex<Vec<Event>>,
    extid_requests: &ExtIdLog,
) {
    let make_stub = |kind: ContentType, uid: u32, md5: [u8; 16]| {
        Box::into_raw(Box::new(ContentInfo {
            r#type: kind.to_underlying(),
            unique_id: uid,
            md5sum: md5,
            ..ContentInfo::default()
        }))
    };
    let mut raw = [
        make_stub(ContentType::CONTENT_TYPE_AI, 0x4141, [0; 16]),
        make_stub(ContentType::CONTENT_TYPE_AI, 0x41, MD5),
    ];
    request_content_list_vector(&mut raw, true);
    assert!(raw[0].is_null(), "unknown stub must be moved into client");
    assert!(!raw[1].is_null(), "duplicate stub must remain with caller");
    delete_info(raw[1]);
    wait_for_event(events, "extid md5 110", &|ev| {
        ev.contains(&Event::Info(110))
    });

    request_content_list_infos(
        vec![ContentInfo {
            r#type: ContentType::CONTENT_TYPE_AI.to_underlying(),
            unique_id: 0x4141,
            md5sum: [0x22; 16],
            ..ContentInfo::default()
        }],
        false,
    );
    wait_for_event(events, "extid any 111", &|ev| {
        ev.contains(&Event::Info(111))
    });
    assert_eq!(
        *extid_requests.lock().unwrap(),
        vec![
            (
                PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID_MD5,
                expected_extid_md5_payload(),
            ),
            (
                PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID,
                expected_extid_payload(),
            ),
        ]
    );

    // Pointer stability across re-fetch by ID: `100` updates version to `2.0` in place and
    // preserves `name == "alpha"`; unknown `999` is ignored.
    let ptr_before = get_content(ContentID::from_base(100));
    events.lock().unwrap().clear();
    request_content_list_ids(&[ContentID::from_base(100), ContentID::from_base(999)]);
    wait_for_event(events, "re-fetch 100", &|ev| ev.contains(&Event::Info(100)));
    let ptr_after = get_content(ContentID::from_base(100));
    assert_eq!(
        ptr_before, ptr_after,
        "ContentInfo pointer must stay stable"
    );
    assert_eq!(info(ptr_after).name.as_slice(), b"alpha");
    assert_eq!(info(ptr_after).version.as_slice(), b"2.0");

    // SOUNDS list: 150 matches NULL_SOUNDS (AlreadyHere), 151 is upgrade, 152 omitted.
    events.lock().unwrap().clear();
    request_content_list_type(ContentType::CONTENT_TYPE_BASE_SOUNDS);
    wait_for_event(events, "2 SOUNDS infos", &|ev| {
        ev.contains(&Event::Info(150)) && ev.contains(&Event::Info(151))
    });
    assert!(get_content(ContentID::from_base(152)).is_null());
    assert_eq!(
        info(get_content(ContentID::from_base(150))).state(),
        ContentInfoState::AlreadyHere
    );
    assert_eq!(
        info(get_content(ContentID::from_base(151))).state(),
        ContentInfoState::Unselected
    );
    assert!(info(get_content(ContentID::from_base(151))).upgrade);
    select_upgrade();
    assert_eq!(
        info(get_content(ContentID::from_base(151))).state(),
        ContentInfoState::Selected
    );
    assert_eq!(
        info(get_content(ContentID::from_base(150))).state(),
        ContentInfoState::AlreadyHere
    );

    // TCP fallback download + mid-stream cancel leaves file open and disconnects.
    unselect_all();
    events.lock().unwrap().clear();
    request_content_list_type(ContentType::CONTENT_TYPE_SCENARIO);
    wait_for_event(events, "scenario 128", &|ev| ev.contains(&Event::Info(128)));
    select(ContentID::from_base(128));
    let mut totals = (0, 0);
    download_selected_content_with(true, |files, bytes| totals = (files, bytes));
    assert_eq!(totals, (1, 1000));
    wait_for_event(events, "fallback progress 128", &|ev| {
        ev.contains(&Event::Progress(128, 100))
    });
    assert!(is_file_open());
    cancel();
    assert!(events.lock().unwrap().contains(&Event::Disconnect));
    assert!(is_file_open());
}

/// Full loopback integration test for `network_content`: connect fail/success/disconnect
/// callbacks, AI/SOUNDS list reception, queued dependency fetch, dependency tree & toggle/select
/// state transitions, external-ID requests (moved vs kept stubs), in-place `ContentInfo` pointer
/// stability across re-fetch, upgrade detection, TCP fallback mid-stream cancel, and `clear()`.
#[test]
#[expect(
    unsafe_code,
    reason = "sets test env var and reads ContentInfo callback pointers"
)]
fn content_client_callbacks_selection_dependency_tree_extid_and_pointer_stability() {
    isolate_test!(isolate_test_record);

    let events = EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    let cbs: &'static ContentWindowCallbacks = leak(ContentWindowCallbacks {
        on_connect: |_, ok| {
            EVENTS
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .push(Event::Connect(ok));
        },
        on_disconnect: |_| {
            EVENTS
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .push(Event::Disconnect);
        },
        on_receive_content_info: |_, ci| {
            // SAFETY: Live ContentInfo pointer supplied by `network_content`.
            let id = unsafe { (*ci).id };
            EVENTS.get().unwrap().lock().unwrap().push(Event::Info(id));
        },
        on_download_progress: |_, ci, bytes| {
            // SAFETY: Live ContentInfo pointer supplied by `network_content`.
            let id = unsafe { (*ci).id };
            EVENTS
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .push(Event::Progress(id, bytes));
        },
        on_download_complete: |_, cid| {
            EVENTS
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .push(Event::Complete(cid.base()));
        },
    });

    let shared = leak(crate::services::Services {
        revision: test_revision,
        ..tt::SHARED
    });
    crate::services_assert::bind_test_services(shared, true);
    assert!(crate::network_core::network_core_initialize());
    crate::window_func::testing::bind();
    crate::thread::testing::observe_new_threads(wait_loop_end);

    let ai_reg = script_config::tests::registry(ScriptInfoKind::AI_INFO, &[]);
    let ai_lib_reg = script_config::tests::registry(ScriptInfoKind::AI_LIBRARY, &[]);

    let mut null_set = SoundsSet::new();
    null_set.base.shortname = NULL_SOUNDS;
    null_set.base.valid_files = 1;
    null_set.base.found_files = 1;
    null_set.base.files[0].hash = [0; 16];
    SoundsSet::media().add_new_set(null_set);

    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    std::fs::create_dir_all(dir.path().join("scenario")).expect("scenario subdir");
    set_autodownload_dir(dir.path());

    let refused_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (server_port, extid_requests) = spawn_content_server();

    let window = WindowRef::new(std::ptr::NonNull::dangling().as_ptr());
    add_window_callback(window, cbs);

    // 1. Connecting to a refused port emits `on_connect(false)`.
    // SAFETY: Isolated child process; no resolver thread is running.
    unsafe {
        std::env::set_var(
            "OTTD_CONTENT_SERVER_CS",
            format!("127.0.0.1:{refused_port}"),
        );
    }
    connect();
    wait_for_event(events, "connect(false)", &|ev| {
        ev.contains(&Event::Connect(false))
    });
    pump_content();

    // 2. Switch to live loopback content server and request AI list.
    // SAFETY: Isolated child process; no resolver thread is running.
    unsafe {
        std::env::set_var("OTTD_CONTENT_SERVER_CS", format!("127.0.0.1:{server_port}"));
    }
    events.lock().unwrap().clear();
    request_content_list_type(ContentType::CONTENT_TYPE_AI);
    wait_for_event(events, "4 AI infos", &|ev| {
        ev.iter().filter(|e| matches!(e, Event::Info(_))).count() >= 4
    });
    assert!(events.lock().unwrap().contains(&Event::Connect(true)));

    assert_selection_and_dependencies(events);
    assert_extid_pointer_stability_sounds_and_fallback_cancel(events, &extid_requests);

    clear();
    assert!(with_infos(<[*mut ContentInfo]>::is_empty));
    remove_window_callback(window);

    bump_loop();
    shutdown();
    tcp_connect::kill_all();
    script_config::tests::free(ai_reg, &[]);
    script_config::tests::free(ai_lib_reg, &[]);
}
