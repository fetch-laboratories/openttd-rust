/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The content client from `network_content.cpp` and `tcp_content.cpp`: metadata, dependency
//! resolution, request/cancellation/completion and download state, packet dispatch and the
//! HTTP transfers. Native leaves keep the socket shell, `ContentInfo` text and lists,
//! files, decompression, timers and windows.
//!
//! The process-wide state is borrowed only inside `with`; every leaf runs after that borrow
//! ends, because sockets, callbacks and errors can reenter these entries. Record pointers are
//! the `ContentInfo` base records the native owner allocates and deletes through leaves.
#![allow(unsafe_code)]

use crate::base_media_base::BaseSetKind;
use crate::base_media_func::has_set;
use crate::company_type::CompanyID;
use crate::consumer::{self, SeparatorUsage};
use crate::container_func::include;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::fios::has_scenario;
use crate::game_state::GameState;
use crate::http::{self, HttpCallback};
use crate::network_config::{
    NETWORK_CONTENT_DESC_LENGTH, NETWORK_CONTENT_FILENAME_LENGTH, NETWORK_CONTENT_NAME_LENGTH,
    NETWORK_CONTENT_TAG_LENGTH, NETWORK_CONTENT_URL_LENGTH, NETWORK_CONTENT_VERSION_LENGTH,
    TCP_MTU, network_content_mirror_uri_string,
};
use crate::network_tcp::{self as tcp, NetworkTCPSocketHandler, Packet};
use crate::newgrf_config::{FindGRFConfigMode, find_grf_config};
use crate::os_abstraction::Socket;
use crate::packet::{self, State as PacketState};
use crate::script_info::ScriptInfoKind;
use crate::script_scanner::has_script;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, native_check};
use crate::string_services::append;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::{
    STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD, STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD_FILE_NOT_WRITABLE,
    STR_CONTENT_ERROR_COULD_NOT_EXTRACT,
};
use crate::tcp_connect;
use crate::tcp_content_type::{
    ContentID, ContentInfo, ContentInfoState, ContentType, PacketContentType,
};
use crate::window_func::close_window_by_id;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct ContentCallback {
    _private: [u8; 0],
}
/// `HasContentProc`: the check whether we (in)directly have the content of one type, matching on
/// the unique ID and possibly the MD5 checksum.
#[derive(Clone, Copy)]
enum HasContent {
    /// `BaseGraphics::HasSet`, `BaseMusic::HasSet` or `BaseSounds::HasSet`.
    BaseSet(BaseSetKind),
    /// `HasGRFConfig`.
    NewGRF,
    /// `AI::HasAI`, `AI::HasAILibrary`, `Game::HasGame` or `Game::HasGameLibrary`.
    Script(ScriptInfoKind),
    /// `HasScenario`, also for heightmaps.
    Scenario,
}

impl HasContent {
    /// `GetHasContentProcforContentType`: get the has-content check function for the given content
    /// type.
    fn for_content_type(r#type: ContentType) -> Option<Self> {
        Some(match r#type {
            ContentType::CONTENT_TYPE_BASE_GRAPHICS => Self::BaseSet(BaseSetKind::GRAPHICS),
            ContentType::CONTENT_TYPE_BASE_MUSIC => Self::BaseSet(BaseSetKind::MUSIC),
            ContentType::CONTENT_TYPE_BASE_SOUNDS => Self::BaseSet(BaseSetKind::SOUNDS),
            ContentType::CONTENT_TYPE_NEWGRF => Self::NewGRF,
            ContentType::CONTENT_TYPE_AI => Self::Script(ScriptInfoKind::AI_INFO),
            ContentType::CONTENT_TYPE_AI_LIBRARY => Self::Script(ScriptInfoKind::AI_LIBRARY),
            ContentType::CONTENT_TYPE_GAME => Self::Script(ScriptInfoKind::GAME_INFO),
            ContentType::CONTENT_TYPE_GAME_LIBRARY => Self::Script(ScriptInfoKind::GAME_LIBRARY),
            ContentType::CONTENT_TYPE_SCENARIO | ContentType::CONTENT_TYPE_HEIGHTMAP => {
                Self::Scenario
            }
            _ => return None,
        })
    }

    /// Call the check function.
    fn has_content(self, ci: &ContentInfo, md5sum: bool) -> bool {
        match self {
            Self::BaseSet(kind) => has_set(kind, ci, md5sum),
            Self::NewGRF => {
                let (mode, md5sum) = if md5sum {
                    (FindGRFConfigMode::FGCM_EXACT, Some(&ci.md5sum))
                } else {
                    (FindGRFConfigMode::FGCM_ANY, None)
                };
                !find_grf_config(ci.unique_id.swap_bytes(), mode, md5sum, 0).is_null()
            }
            Self::Script(kind) => has_script(kind, ci, md5sum),
            Self::Scenario => has_scenario(ci, md5sum),
        }
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// A native `std::vector<ContentID>` viewed for the producing call.
    #[derive(Clone, Copy)]
    "OpenTTDContentIdSpan" ["content_ids"] => pub struct IdSpan {
        pub data: *const u32,
        pub size: usize,
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The socket shell, the records' text and lists, files and timers, which are
    /// native.
    "OpenTTDContentServices" ["network_content"] => pub struct Services {
        pub callback_complete: extern "C" fn(*mut ContentCallback, u32),
        pub callback_connect: extern "C" fn(*mut ContentCallback, bool),
        pub callback_disconnect: extern "C" fn(*mut ContentCallback),
        pub callback_progress: extern "C" fn(*mut ContentCallback, *const ContentInfo, i32),
        pub callback_receive: extern "C" fn(*mut ContentCallback, *const ContentInfo),
        /// `_network_content_client`.
        pub client: *mut NetworkTCPSocketHandler,
        /// `CloseSocket`.
        pub close_socket: extern "C" fn(),
        /// `_openttd_content_version`.
        pub content_version: extern "C" fn() -> ByteSpan,
        pub dependencies: extern "C" fn(*const ContentInfo) -> IdSpan,
        pub dependency_push: extern "C" fn(*mut ContentInfo, u32),
        pub description: extern "C" fn(*mut ContentInfo) -> *mut c_void,
        /// `GunzipFile`, then remove the archive, scan the tar and extract music.
        pub extract: extern "C" fn(*const ContentInfo) -> u8,
        pub file_close: extern "C" fn(),
        /// Open the compressed download file for writing.
        pub file_create: extern "C" fn(*const ContentInfo) -> u8,
        pub file_open: extern "C" fn() -> u8,
        /// `fwrite` to the current file.
        pub file_write: extern "C" fn(*const u8, usize) -> usize,
        pub filename: extern "C" fn(*mut ContentInfo) -> *mut c_void,
        pub info_assign: extern "C" fn(*mut ContentInfo, *const ContentInfo),
        pub info_delete: extern "C" fn(*mut ContentInfo),
        pub info_new: extern "C" fn() -> *mut ContentInfo,
        /// The record at an index of a `ContentVector`.
        pub list_get: extern "C" fn(*mut c_void, usize) -> *mut ContentInfo,
        /// The record at an index of a `ContentVector`, which gives it up.
        pub list_release: extern "C" fn(*mut c_void, usize) -> *mut ContentInfo,
        /// The size of a `ContentVector`.
        pub list_size: extern "C" fn(*const c_void) -> usize,
        pub name: extern "C" fn(*mut ContentInfo) -> *mut c_void,
        /// `_request_queue_timeout.Reset()`.
        pub queue_reset: extern "C" fn(),
        /// Take the open socket `(intptr_t)sock`, and `Reopen()`.
        pub socket_open: extern "C" fn(isize),
        pub string_assign: extern "C" fn(*mut c_void, *const c_void),
        pub string_empty: extern "C" fn(*const c_void) -> u8,
        /// Append an empty tag and return it.
        pub tag: extern "C" fn(*mut ContentInfo) -> *mut c_void,
        /// Only [`Services::tcp`] dereferences it.
        pub tcp: *const tcp::Services,
        /// `NetworkTCPSocketHandler::CloseConnection`.
        pub tcp_close: extern "C" fn(),
        /// Append a record to a `ConstContentVector`.
        pub tree_push: extern "C" fn(*mut c_void, *const ContentInfo),
        pub url: extern "C" fn(*mut ContentInfo) -> *mut c_void,
        pub version: extern "C" fn(*mut ContentInfo) -> *mut c_void,
    }
}
impl Services {
    /// The TCP layer's table.
    fn tcp(&self) -> &'static tcp::Services {
        // SAFETY: C++ fills the field with the process-lifetime table.
        unsafe { &*self.tcp }
    }
}

/// `ClientNetworkContentSocketHandler::IDLE_TIMEOUT`.
const IDLE_TIMEOUT: i64 = 60_000_000_000;
/// `CONTENT_QUEUE_TIMEOUT`.
const CONTENT_QUEUE_TIMEOUT: i64 = 100_000_000;
/// `MAX_PACKETS_TO_RECEIVE`.
const MAX_PACKETS_TO_RECEIVE: i32 = 42;
/// We can only send a limited number of IDs in one packet. Its size and type
/// come first, then a uint16 count; the remaining bytes hold the IDs.
const MAX_CONTENT_IDS_PER_PACKET: usize =
    (TCP_MTU - size_of::<packet::PacketSize>() - size_of::<u8>() - size_of::<u16>())
        / size_of::<u32>();

struct Client {
    callbacks: Vec<*mut ContentCallback>,
    requested: Vec<ContentID>,
    queued: Vec<ContentID>,
    infos: Vec<*mut ContentInfo>,
    /// `reverse_dependency_map`: libstdc++'s `unordered_multimap::emplace` places a new
    /// element before its equal keys, so `equal_range` visits each key's parents newest first.
    reverse: BTreeMap<ContentID, Vec<ContentID>>,
    http_response: Vec<u8>,
    http_response_index: i32,
    cur_info: *mut ContentInfo,
    is_connecting: bool,
    last_activity: i64,
}

static CLIENT: GameState<Client> = GameState::new(Client {
    callbacks: Vec::new(),
    requested: Vec::new(),
    queued: Vec::new(),
    infos: Vec::new(),
    reverse: BTreeMap::new(),
    http_response: Vec::new(),
    http_response_index: -2,
    cur_info: std::ptr::null_mut(),
    is_connecting: false,
    last_activity: 0,
});
/// `is_cancelled`, which [`HttpHandler`] gives the HTTP client.
static CANCELLED: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    // SAFETY: Serialized by the game-state mutex; callers end the borrow before any leaf.
    f(unsafe { &mut *CLIENT.get() })
}

/// A live record; the original dereferences a null parent or dependency without a check.
fn info<'a>(ci: *const ContentInfo) -> &'a ContentInfo {
    // SAFETY: Records stay live until `Clear` or a stub merge deletes them, as in the original.
    unsafe { ci.as_ref() }.expect("content record")
}
fn info_mut<'a>(ci: *mut ContentInfo) -> &'a mut ContentInfo {
    // SAFETY: As `info`; no other Rust reference to the record is live.
    unsafe { ci.as_mut() }.expect("content record")
}

fn socket(s: &Services) -> *mut packet::NetworkSocketHandler {
    (s.tcp().base_socket)(s.client)
}

impl Client {
    fn get_content(&self, cid: ContentID) -> *mut ContentInfo {
        self.infos
            .iter()
            .copied()
            .find(|&ci| info(ci).id() == cid)
            .unwrap_or(std::ptr::null_mut())
    }
}

fn get_content(cid: ContentID) -> *mut ContentInfo {
    with(|c| c.get_content(cid))
}

fn notify(each: impl Fn(*mut ContentCallback)) {
    // A callback may add callbacks or remove itself.
    let mut i = 0;
    while let Some(cb) = with(|c| c.callbacks.get(i).copied()) {
        each(cb);
        if with(|c| c.callbacks.get(i) == Some(&cb)) {
            i += 1;
        }
    }
}

fn on_connect(s: &Services, success: bool) {
    notify(|cb| (s.callback_connect)(cb, success));
}
fn on_disconnect(s: &Services) {
    notify(|cb| (s.callback_disconnect)(cb));
}
fn on_receive_content_info(s: &Services, ci: *const ContentInfo) {
    notify(|cb| (s.callback_receive)(cb, ci));
}
fn on_download_progress(s: &Services, ci: *const ContentInfo, bytes: i32) {
    notify(|cb| (s.callback_progress)(cb, ci, bytes));
}
fn on_download_complete(s: &Services, cid: ContentID) {
    let ci = get_content(cid);
    if !ci.is_null() {
        info_mut(ci).set_state(ContentInfoState::AlreadyHere);
    }
    notify(|cb| (s.callback_complete)(cb, cid.base()));
}

fn new_packet(s: &Services, kind: PacketContentType, limit: usize) -> PacketState {
    unsafe { packet::new_outgoing(socket(s), s.tcp().packet, kind.to_underlying(), limit) }
}
fn send_packet(s: &Services, mut p: PacketState) {
    unsafe { packet::prepare_to_send(&raw mut p, s.tcp().packet) };
    (s.tcp().packet_enqueue)(s.client, &raw mut p);
}

fn recv_string(
    s: &Services,
    p: *mut PacketState,
    text: *mut c_void,
    length: usize,
    settings: StringValidationSettings,
) {
    unsafe {
        packet::recv_string_into(
            packet::ReceiveContext {
                state: p,
                services: s.tcp().packet,
            },
            length,
            settings,
            |bytes| {
                append(text, bytes);
            },
        );
    }
}

fn connect(s: &Services) {
    if (s.tcp().valid)(s.client) || with(|c| c.is_connecting) {
        return;
    }
    CANCELLED.store(false, Ordering::Relaxed);
    with(|c| c.is_connecting = true);
    tcp_connect::create_content(NetworkContentConnecter(s));
}

fn close_connection(s: &Services) {
    (s.tcp_close)();
    if !(s.tcp().valid)(s.client) {
        return;
    }
    (s.close_socket)();
    on_disconnect(s);
}

fn handle_packet(s: &Services, p: *mut PacketState) -> bool {
    let kind = PacketContentType::from_underlying(unsafe { packet::recv_uint8(p, s.tcp().packet) });
    let quit = unsafe { (s.tcp().packet.has_quit)(socket(s)) };
    match if quit {
        PacketContentType::PACKET_CONTENT_END
    } else {
        kind
    } {
        PacketContentType::PACKET_CONTENT_SERVER_INFO => receive_server_info(s, p),
        PacketContentType::PACKET_CONTENT_SERVER_CONTENT => receive_server_content(s, p),
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_LIST
        | PacketContentType::PACKET_CONTENT_CLIENT_INFO_ID
        | PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID
        | PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID_MD5
        | PacketContentType::PACKET_CONTENT_CLIENT_CONTENT => {
            debug!(
                net,
                0,
                "[tcp/content] Received illegal packet type {}",
                kind.to_underlying()
            );
            false
        }
        _ => {
            if quit {
                debug!(
                    net,
                    0,
                    "[tcp/content] Received invalid packet type {}",
                    kind.to_underlying()
                );
            } else {
                debug!(net, 0, "[tcp/content] Received illegal packet");
            }
            false
        }
    }
}

/// `NetworkTCPSocketHandler::ReceivePacket` using the integrated TCP and packet owners.
fn receive_packet(s: &Services) -> *mut Packet {
    match unsafe {
        tcp::receive_packet(tcp::Context {
            services: s.tcp(),
            socket: s.client,
        })
    } {
        tcp::Receive::None => std::ptr::null_mut(),
        tcp::Receive::Close => {
            close_connection(s);
            std::ptr::null_mut()
        }
        tcp::Receive::Ready => {
            let p = (s.tcp().receive_packet)(s.client);
            if !unsafe { packet::prepare_to_read(p, s.tcp().packet) } {
                debug!(
                    net,
                    0, "Invalid packet received (too small / decryption error)"
                );
                close_connection(s);
                return std::ptr::null_mut();
            }
            (s.tcp().receive_take)(s.client)
        }
    }
}

/// `NetworkContentSocketHandler::ReceivePackets`: a bounded batch per call.
fn receive_packets(s: &Services) -> bool {
    // Resolving parent/child relations and toggle state can make reception expensive.
    // Show progress to the user rather than processing everything before an update.
    // Unknown dependencies also trigger extra requests after the main lists, so all
    // content cannot reliably arrive in one batch. Handle an arbitrary number now
    // and the remainder in subsequent, almost immediate cycles: similar speed,
    // with a more responsive interface. Choosing that arbitrary count is the question.
    let mut i = MAX_PACKETS_TO_RECEIVE;
    loop {
        i -= 1;
        if i == 0 {
            break;
        }
        let p = receive_packet(s);
        if p.is_null() {
            break;
        }
        let cont = handle_packet(s, (s.tcp().packet_record)(p));
        tcp::destroy_packet(s.tcp(), p);
        if !cont {
            return true;
        }
    }
    i != MAX_PACKETS_TO_RECEIVE - 1
}

fn receive_server_info(s: &Services, p: *mut PacketState) -> bool {
    let packets = s.tcp().packet;
    let ci = (s.info_new)();
    unsafe {
        info_mut(ci).r#type = packet::recv_uint8(p, packets);
        info_mut(ci).id = packet::recv_uint32(p, packets);
        info_mut(ci).filesize = packet::recv_uint32(p, packets);
    }
    let plain =
        StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);
    recv_string(s, p, (s.name)(ci), NETWORK_CONTENT_NAME_LENGTH, plain);
    recv_string(s, p, (s.version)(ci), NETWORK_CONTENT_VERSION_LENGTH, plain);
    recv_string(s, p, (s.url)(ci), NETWORK_CONTENT_URL_LENGTH, plain);
    let multiline =
        plain | StringValidationSettings::from_element(StringValidationSetting::AllowNewline);
    recv_string(
        s,
        p,
        (s.description)(ci),
        NETWORK_CONTENT_DESC_LENGTH,
        multiline,
    );
    unsafe {
        info_mut(ci).unique_id = packet::recv_uint32(p, packets);
        (&mut *p).recv_bytes(&mut info_mut(ci).md5sum);
    }
    let dependency_count = unsafe { packet::recv_uint8(p, packets) };
    for _ in 0..dependency_count {
        let dependency = ContentID::from_base(unsafe { packet::recv_uint32(p, packets) });
        (s.dependency_push)(ci, dependency.base());
        let parent = info(ci).id();
        with(|c| c.reverse.entry(dependency).or_default().push(parent));
    }
    let tag_count = unsafe { packet::recv_uint8(p, packets) };
    for _ in 0..tag_count {
        recv_string(s, p, (s.tag)(ci), NETWORK_CONTENT_TAG_LENGTH, plain);
    }

    if !info(ci).is_valid() {
        close_connection(s);
        (s.info_delete)(ci);
        return false;
    }

    let proc = HasContent::for_content_type(info(ci).r#type());
    if let Some(proc) = proc {
        if proc.has_content(info(ci), true) {
            info_mut(ci).set_state(ContentInfoState::AlreadyHere);
        } else {
            info_mut(ci).set_state(ContentInfoState::Unselected);
            if proc.has_content(info(ci), false) {
                info_mut(ci).upgrade = true;
            }
        }
    } else {
        info_mut(ci).set_state(ContentInfoState::Unselected);
    }

    // Something we do not have with file size 0 does not exist in the system.
    if info(ci).state() == ContentInfoState::Unselected && info(ci).filesize == 0 {
        info_mut(ci).set_state(ContentInfoState::DoesNotExist);
    }

    // Do we already have a stub for this?
    let stub = with(|c| {
        c.infos.iter().copied().find(|&ici| {
            let (old, new) = (info(ici), info(ci));
            old.r#type() == new.r#type()
                && old.unique_id == new.unique_id
                && new.md5sum == old.md5sum
        })
    });
    if let Some(ici) = stub {
        // Preserve the name if possible.
        if (s.string_empty)((s.name)(ci)) != 0 {
            (s.string_assign)((s.name)(ci), (s.name)(ici));
        }
        if info(ici).is_selected() {
            info_mut(ci).set_state(info(ici).state());
        }
        // The content window may have selected the stub, so we cannot delete it.
        // Keep its address and take the new values, except those just preserved.
        (s.info_assign)(ici, ci);
        on_receive_content_info(s, ici);
        (s.info_delete)(ci);
        return true;
    }

    // Missing content info is not listed.
    if info(ci).filesize == 0 {
        (s.info_delete)(ci);
        return true;
    }

    with(|c| c.infos.push(ci));

    // Incoming data means that dependencies might need reconsideration.
    for parent in reverse_lookup_tree_dependency(ci) {
        check_dependency_state(s, parent);
    }

    on_receive_content_info(s, ci);
    true
}

fn request_content_list_type(s: &Services, kind: ContentType) {
    if kind == ContentType::CONTENT_TYPE_END {
        for kind in [
            ContentType::CONTENT_TYPE_BASE_GRAPHICS,
            ContentType::CONTENT_TYPE_BASE_MUSIC,
            ContentType::CONTENT_TYPE_BASE_SOUNDS,
            ContentType::CONTENT_TYPE_SCENARIO,
            ContentType::CONTENT_TYPE_HEIGHTMAP,
            ContentType::CONTENT_TYPE_AI,
            ContentType::CONTENT_TYPE_AI_LIBRARY,
            ContentType::CONTENT_TYPE_GAME,
            ContentType::CONTENT_TYPE_GAME_LIBRARY,
            ContentType::CONTENT_TYPE_NEWGRF,
        ] {
            request_content_list_type(s, kind);
        }
        return;
    }

    connect(s);

    let mut p = new_packet(
        s,
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_LIST,
        crate::network_config::COMPAT_MTU,
    );
    p.send_uint8(kind.to_underlying());
    p.send_uint32(0xffff_ffff);
    p.send_uint8(1);
    p.send_string(b"vanilla");
    p.send_string(unsafe { (s.content_version)().bytes() });
    // Patchpacks can extend this list with a branch name and version. The BaNaNaS
    // metadata compatibility list filters that branch; web-interface listing is
    // requested through an issue at https://github.com/OpenTTD/bananas-api.
    // For example: Send_string("patchpack"), Send_string(patchpack_content_version).
    send_packet(s, p);
}

fn request_content_list_ids(s: &Services, content_ids: &[ContentID]) {
    if content_ids.is_empty() {
        return;
    }

    connect(s);

    for chunk in content_ids.chunks(MAX_CONTENT_IDS_PER_PACKET) {
        let mut p = new_packet(s, PacketContentType::PACKET_CONTENT_CLIENT_INFO_ID, TCP_MTU);
        #[allow(clippy::cast_possible_truncation)]
        p.send_uint16(chunk.len() as u16);
        for &id in chunk {
            p.send_uint32(id.base());
        }
        send_packet(s, p);
    }
}

fn request_content_list_vector(s: &Services, cv: *mut c_void, send_md5sum: bool) {
    if cv.is_null() {
        return;
    }

    connect(s);

    let count = (s.list_size)(cv);
    native_check!(count < 255);
    native_check!(
        count
            < (TCP_MTU - size_of::<packet::PacketSize>() - size_of::<u8>() - size_of::<u8>())
                / (size_of::<u8>()
                    + size_of::<u32>()
                    + if send_md5sum {
                        crate::md5::MD5_HASH_BYTES
                    } else {
                        0
                    }),
    );

    let kind = if send_md5sum {
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID_MD5
    } else {
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_EXTID
    };
    let mut p = new_packet(s, kind, TCP_MTU);
    #[allow(clippy::cast_possible_truncation)]
    p.send_uint8(count as u8);
    for i in 0..count {
        let ci = info((s.list_get)(cv, i));
        p.send_uint8(ci.r#type);
        p.send_uint32(ci.unique_id);
        if send_md5sum {
            p.send_bytes(&ci.md5sum);
        }
    }
    send_packet(s, p);

    for i in 0..count {
        let ci = info((s.list_get)(cv, i));
        let found = with(|c| {
            c.infos.iter().any(|&ci2| {
                let ci2 = info(ci2);
                ci.r#type() == ci2.r#type()
                    && ci.unique_id == ci2.unique_id
                    && (!send_md5sum || ci.md5sum == ci2.md5sum)
            })
        });
        if !found {
            let owned = (s.list_release)(cv, i);
            with(|c| c.infos.push(owned));
        }
    }
}

fn download_selected_content(s: &Services, files: &mut u32, bytes: &mut u32, fallback: bool) {
    *bytes = 0;

    let mut content = Vec::new();
    with(|c| {
        for &ci in &c.infos {
            let ci = info(ci);
            if !ci.is_selected() || ci.state() == ContentInfoState::AlreadyHere {
                continue;
            }
            content.push(ci.id());
            *bytes = bytes.wrapping_add(ci.filesize);
        }
    });

    #[allow(clippy::cast_possible_truncation)]
    {
        *files = content.len() as u32;
    }

    // If there is nothing to download, do nothing.
    if *files == 0 {
        return;
    }

    CANCELLED.store(false, Ordering::Relaxed);

    if fallback {
        download_selected_content_fallback(s, &content);
    } else {
        download_selected_content_http(s, &content);
    }
}

fn download_selected_content_http(s: &Services, content: &[ContentID]) {
    let mut content_request = String::new();
    for id in content {
        let _ = writeln!(content_request, "{}", id.base());
    }

    with(|c| c.http_response_index = -1);

    let uri = network_content_mirror_uri_string();
    http::connect(&uri, HttpHandler::of(s), content_request.into_bytes());
}

fn download_selected_content_fallback(s: &Services, content: &[ContentID]) {
    connect(s);

    for chunk in content.chunks(MAX_CONTENT_IDS_PER_PACKET) {
        let mut p = new_packet(s, PacketContentType::PACKET_CONTENT_CLIENT_CONTENT, TCP_MTU);
        #[allow(clippy::cast_possible_truncation)]
        p.send_uint16(chunk.len() as u16);
        for &id in chunk {
            p.send_uint32(id.base());
        }
        send_packet(s, p);
    }
}

fn replace_cur_info(s: &Services) -> *mut ContentInfo {
    let info = (s.info_new)();
    let old = with(|c| std::mem::replace(&mut c.cur_info, info));
    if !old.is_null() {
        (s.info_delete)(old);
    }
    info
}

fn receive_server_content(s: &Services, p: *mut PacketState) -> bool {
    if (s.file_open)() != 0 {
        return receive_content_data(s, p);
    }
    {
        // Without an open file this is the first packet, with metadata.
        let packets = s.tcp().packet;
        let ci = replace_cur_info(s);
        unsafe {
            info_mut(ci).r#type = packet::recv_uint8(p, packets);
            info_mut(ci).id = packet::recv_uint32(p, packets);
            info_mut(ci).filesize = packet::recv_uint32(p, packets);
        }
        let plain = StringValidationSettings::from_element(
            StringValidationSetting::ReplaceWithQuestionMark,
        );
        recv_string(
            s,
            p,
            (s.filename)(ci),
            NETWORK_CONTENT_FILENAME_LENGTH,
            plain,
        );

        if !before_download(s) {
            close_connection(s);
            return false;
        }
    }
    true
}

/// A data packet of the open download.
fn receive_content_data(s: &Services, p: *mut PacketState) -> bool {
    {
        // With an open file the packet holds downloaded data.
        #[allow(clippy::cast_possible_wrap)]
        let to_read = unsafe { (*p).remaining() } as isize;
        if to_read != 0 && transfer_out(s, p) != to_read {
            show_not_writable();
            close_connection(s);
            (s.file_close)();
            return false;
        }

        let ci = with(|c| c.cur_info);
        #[allow(clippy::cast_possible_truncation)]
        on_download_progress(s, ci, to_read as i32);

        if to_read == 0 {
            after_download(s);
        }
    }

    true
}

/// Close the download window and report an unwritable file, as `Receive_SERVER_CONTENT` and
/// `BeforeDownload` do when the file cannot be written.
fn show_not_writable() {
    close_window_by_id(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_CONTENT_DOWNLOAD),
        true,
        0,
    );
    show_error_message(
        &get_encoded_string(STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD, &[]),
        &get_encoded_string(STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD_FILE_NOT_WRITABLE, &[]),
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `Packet::TransferOut` into the current file.
fn transfer_out(s: &Services, p: *mut PacketState) -> isize {
    #[allow(clippy::cast_possible_wrap)]
    let Ok(bytes) = unsafe {
        packet::transfer_out_with_limit(
            p,
            |data, amount| Ok::<_, Infallible>((s.file_write)(data, amount) as isize),
            usize::MAX,
        )
    };
    bytes
}

fn before_download(s: &Services) -> bool {
    let ci = with(|c| c.cur_info);
    if !info(ci).is_valid() {
        with(|c| c.cur_info = std::ptr::null_mut());
        (s.info_delete)(ci);
        return false;
    }

    // A nonzero file size means a download.
    if info(ci).filesize != 0 && (s.file_create)(ci) == 0 {
        show_not_writable();
        return false;
    }
    true
}

fn after_download(s: &Services) {
    // Reading nothing marks the end of the stream; extract the archive and make it known.
    (s.file_close)();

    let ci = with(|c| c.cur_info);
    if (s.extract)(ci) != 0 {
        on_download_complete(s, info(ci).id());
    } else {
        show_error_message(
            &get_encoded_string(STR_CONTENT_ERROR_COULD_NOT_EXTRACT, &[]),
            &EncodedString::default(),
            WarningLevel::WL_ERROR,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }
}

/// `ClientNetworkContentSocketHandler` as the `HTTPCallback` of its transfers.
struct HttpHandler {
    /// The one process-lifetime table that every export takes.
    services: *const Services,
}

// SAFETY: The table lives for the process, and only the game's thread calls the handler's
// functions. Another thread can only drop it, which leaves the table alone.
#[expect(unsafe_code, reason = "another thread may drop the callback")]
unsafe impl Send for HttpHandler {}

impl HttpHandler {
    fn of(s: &Services) -> Box<dyn HttpCallback> {
        Box::new(Self { services: s })
    }

    #[expect(unsafe_code, reason = "a reference to the process-lifetime table")]
    fn services(&self) -> &Services {
        // SAFETY: C++ passes every export the one table, which lives for the process.
        unsafe { &*self.services }
    }
}

impl HttpCallback for HttpHandler {
    fn on_failure(&self) {
        on_failure(self.services());
    }

    fn on_receive_data(&self, data: Option<&[u8]>) {
        on_receive_data(self.services(), data);
    }

    fn is_cancelled(&self) -> bool {
        CANCELLED.load(Ordering::Relaxed)
    }
}

/// `OnFailure`, also called to clean up after the last HTTP download.
fn on_failure(s: &Services) {
    with(|c| {
        c.http_response = Vec::new();
        c.http_response_index = -2;
    });

    if (s.file_open)() != 0 {
        let ci = with(|c| c.cur_info);
        on_download_progress(s, ci, -1);
        (s.file_close)();
    }

    // On failure the rest downloads through the fallback protocol.
    if !CANCELLED.load(Ordering::Relaxed) {
        let (mut files, mut bytes) = (0, 0);
        download_selected_content(s, &mut files, &mut bytes, true);
    }
}

/// `OnReceiveData`: `data` is `None` when all data has been received.
fn on_receive_data(s: &Services, data: Option<&[u8]>) {
    native_assert!(data.is_none_or(|data| !data.is_empty()));
    /* Ignore any latent data coming from a connection we closed. */
    let index = with(|c| c.http_response_index);
    if index == -2 {
        return;
    }

    if index == -1 {
        if let Some(data) = data {
            /* Append the rest of the response. */
            with(|c| c.http_response.extend_from_slice(data));
            return;
        }
        with(|c| {
            /* Make sure the response is properly terminated. */
            c.http_response.push(0);

            /* And prepare for receiving the rest of the data. */
            c.http_response_index = 0;
        });
    }

    if let Some(data) = data {
        /* We have data, so write it to the file. */
        if (s.file_write)(data.as_ptr(), data.len()) == data.len() {
            let ci = with(|c| c.cur_info);
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            /* Just received the data. */
            on_download_progress(s, ci, data.len() as i32);
        } else {
            /* Writing failed somehow, let try via the old method. */
            on_failure(s);
        }

        /* Nothing more to do now. */
        return;
    }

    if (s.file_open)() != 0 {
        /* We've finished downloading a file. */
        after_download(s);
    }

    #[allow(clippy::cast_sign_loss)]
    if with(|c| c.http_response_index as u32 as usize >= c.http_response.len()) {
        /* It's not a real failure, but if there's
         * nothing more to download it helps with
         * cleaning up the stuff we allocated. */
        on_failure(s);
        return;
    }

    /* When we haven't opened a file this must be our first packet with metadata. */
    let ci = replace_cur_info(s);
    if parse_response_line(s, ci).is_none() {
        on_failure(s);
    }
}

/// The `StringConsumer` reads of one mirror response line.
struct Line<'a> {
    src: &'a [u8],
    position: usize,
}
impl<'a> Line<'a> {
    fn left(&self) -> &'a [u8] {
        &self.src[self.position..]
    }
    /// `ReadIntegerBase<T>(10)`: logs a parse error, then always skips the integer.
    fn read_integer(&mut self, width: u8) -> u32 {
        let src = self.left();
        let result = crate::integer::parse(src, 10, width, false, false);
        if result.error_kind != 0 {
            let part = &src[result.error_offset..];
            let head = &part[..result.error_length.min(part.len())];
            if result.error_kind == crate::integer::INTEGER_NEGATIVE_HEX_OUT_OF_RANGE {
                debug!(misc, 0, "Integer out of range: '{}'", Bytes(head));
            } else {
                let tail = &part[head.len()..];
                debug!(
                    misc,
                    0,
                    "{}: '{}'+'{}'",
                    if result.error_kind == crate::integer::INTEGER_OUT_OF_RANGE {
                        "Integer out of range"
                    } else {
                        "Cannot parse integer"
                    },
                    Bytes(head),
                    Bytes(&tail[..tail.len().min(4)])
                );
            }
        }
        self.position += crate::integer::skip(src, 10);
        #[allow(clippy::cast_possible_truncation)]
        if result.length > 0 {
            result.value_bits as u32
        } else {
            0
        }
    }
    fn read_if(&mut self, prefix: &[u8]) -> bool {
        let result = consumer::prefix(self.left(), prefix);
        self.position += result.length;
        result.matched != 0
    }
    /// `SkipUntilChar(c, KEEP_SEPARATOR)`.
    fn skip_until(&mut self, c: u8) {
        self.position +=
            consumer::until(self.left(), &[c], SeparatorUsage::KEEP_SEPARATOR).consumed_length;
    }
    /// `ReadUntilChar(c, KEEP_SEPARATOR)`.
    fn read_until(&mut self, c: u8) -> &'a [u8] {
        let left = self.left();
        let result = consumer::until(left, &[c], SeparatorUsage::KEEP_SEPARATOR);
        self.position += result.consumed_length;
        &left[..result.result_length]
    }
}

/// The mirror response loop; `None` is the original's thrown failure.
fn parse_response_line(s: &Services, ci: *mut ContentInfo) -> Option<()> {
    // Leaves below never touch the response, so its buffer stays put for the loop.
    let (data, size) = with(|c| (c.http_response.as_ptr(), c.http_response.len()));
    // SAFETY: The response stays allocated and unmodified until this loop ends.
    let response = unsafe { std::slice::from_raw_parts(data, size) };
    loop {
        #[allow(clippy::cast_sign_loss)]
        let index = with(|c| c.http_response_index) as usize;
        let buffer = &response[index..];
        let len = buffer.iter().position(|&b| b == b'\n')?;
        /* Update the index for the next one */
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        with(|c| {
            c.http_response_index = c.http_response_index.wrapping_add((len + 1) as i32);
        });

        let mut line = Line {
            src: &buffer[..len],
            position: 0,
        };

        // Read the ID.
        info_mut(ci).id = line.read_integer(32);
        if !line.read_if(b",") {
            return None;
        }
        // Read the type.
        #[allow(clippy::cast_possible_truncation)]
        {
            info_mut(ci).r#type = line.read_integer(32) as u8;
        }
        if !line.read_if(b",") {
            return None;
        }
        // Read the file size.
        info_mut(ci).filesize = line.read_integer(32);
        if !line.read_if(b",") {
            return None;
        }

        // Read the URL.
        let url = line.left();

        /* Is it a fallback URL? If so, just continue with the next one. */
        if line.read_if(b"ottd") {
            // Have we gone through all lines?
            #[allow(clippy::cast_sign_loss)]
            if with(|c| c.http_response_index as usize) >= size {
                return None;
            }
            continue;
        }

        line.skip_until(b'/');
        /* Skip all but the last part. There must be at least one / though */
        let mut filename;
        loop {
            if !line.read_if(b"/") {
                return None;
            }
            filename = line.read_until(b'/');
            if line.left().is_empty() {
                break;
            }
        }

        /* Remove the extension from the string. */
        for _ in 0..2 {
            let pos = filename.iter().rposition(|&b| b == b'.')?;
            filename = &filename[..pos];
        }

        /* Copy the string, without extension, to the filename. */
        unsafe { append((s.filename)(ci), filename) };

        /* Request the next file. */
        if !before_download(s) {
            return None;
        }

        // A copy: a request that fails at once frees the response that the URL is part of.
        let url = url.to_vec();
        http::connect(&url, HttpHandler::of(s), Vec::new());
        return Some(());
    }
}

fn download_content_info(s: &Services, cid: ContentID) {
    // Content already tried is not requested again.
    if with(|c| {
        if c.requested.contains(&cid) {
            return true;
        }
        c.requested.push(cid);
        c.queued.push(cid);
        false
    }) {
        return;
    }
    (s.queue_reset)();
}

fn request_queued_content_info(s: &Services) {
    if with(|c| c.queued.is_empty()) {
        return;
    }

    // Wait until data briefly stops arriving before making the request.
    if (s.tcp().now)() <= with(|c| c.last_activity).wrapping_add(CONTENT_QUEUE_TIMEOUT) {
        (s.queue_reset)();
        return;
    }

    // Move the queue locally so more IDs can be queued for later.
    let queue = with(|c| {
        let mut queue = std::mem::take(&mut c.queued);
        // Remove IDs received since the request was queued.
        queue.retain(|&id| !c.infos.iter().any(|&ci| info(ci).id() == id));
        queue
    });

    request_content_list_ids(s, &queue);
}

fn select(s: &Services, cid: ContentID) {
    let ci = get_content(cid);
    if ci.is_null() || info(ci).state() != ContentInfoState::Unselected {
        return;
    }
    info_mut(ci).set_state(ContentInfoState::Selected);
    check_dependency_state(s, ci);
}

fn unselect(s: &Services, cid: ContentID) {
    let ci = get_content(cid);
    if ci.is_null() || !info(ci).is_selected() {
        return;
    }
    info_mut(ci).set_state(ContentInfoState::Unselected);
    check_dependency_state(s, ci);
}

/// `SelectAll`: select everything we can select.
fn select_all(s: &Services) {
    let mut i = 0;
    while let Some(ci) = with(|c| c.infos.get(i).copied()) {
        i += 1;
        if info(ci).state() == ContentInfoState::Unselected {
            info_mut(ci).set_state(ContentInfoState::Selected);
            check_dependency_state(s, ci);
        }
    }
}

/// `SelectUpgrade`: select everything that's an update for something we've got.
fn select_upgrade(s: &Services) {
    let mut i = 0;
    while let Some(ci) = with(|c| c.infos.get(i).copied()) {
        i += 1;
        if info(ci).state() == ContentInfoState::Unselected && info(ci).upgrade {
            info_mut(ci).set_state(ContentInfoState::Selected);
            check_dependency_state(s, ci);
        }
    }
}

fn reverse_lookup_dependency(parents: &mut Vec<*mut ContentInfo>, child: *const ContentInfo) {
    let id = info(child).id();
    with(|c| {
        if let Some(ids) = c.reverse.get(&id) {
            for &parent in ids.iter().rev() {
                parents.push(c.get_content(parent));
            }
        }
    });
}

fn reverse_lookup_tree_dependency(child: *mut ContentInfo) -> Vec<*mut ContentInfo> {
    let mut tree = vec![child];
    // First find the direct parents. Adding items can reallocate and move the
    // vector storage, invalidating a normal iterator, so walk by indices.
    let mut i = 0;
    while i < tree.len() {
        let mut parents = Vec::new();
        reverse_lookup_dependency(&mut parents, tree[i]);
        for ci in parents {
            include(&mut tree, &ci);
        }
        i += 1;
    }
    tree
}

fn dependency_at(s: &Services, ci: *const ContentInfo, index: usize) -> Option<ContentID> {
    let span = (s.dependencies)(ci);
    // SAFETY: The native vector is live and unmodified for this read.
    (index < span.size).then(|| ContentID::from_base(unsafe { *span.data.add(index) }))
}

fn check_dependency_state(s: &Services, ci: *mut ContentInfo) {
    if info(ci).is_selected() || info(ci).state() == ContentInfoState::AlreadyHere {
        // Selection is easy: walk all children and mark them autoselected. This records
        // automatic selection so removing a dependency can unselect them.
        let mut k = 0;
        while let Some(dependency) = dependency_at(s, ci, k) {
            k += 1;
            let c = get_content(dependency);
            if c.is_null() {
                download_content_info(s, dependency);
            } else if info(c).state() == ContentInfoState::Unselected {
                info_mut(c).set_state(ContentInfoState::Autoselected);
                check_dependency_state(s, c);
            }
        }
        return;
    }

    if info(ci).state() != ContentInfoState::Unselected {
        return;
    }

    // For unselection, find and unselect our parents. Then unselect the children
    // that are not otherwise needed as dependencies, but only when autoselected.
    let mut parents = Vec::new();
    reverse_lookup_dependency(&mut parents, ci);
    for &c in &parents {
        if !info(c).is_selected() {
            continue;
        }
        unselect(s, info(c).id());
    }

    let mut k = 0;
    while let Some(dependency) = dependency_at(s, ci, k) {
        k += 1;
        let c = get_content(dependency);
        if c.is_null() {
            download_content_info(s, dependency);
            continue;
        }
        if info(c).state() != ContentInfoState::Autoselected {
            continue;
        }

        // Only unselect when this content is the only parent.
        parents.clear();
        reverse_lookup_dependency(&mut parents, c);

        // First check whether anything depends on us.
        let mut sel_count = 0;
        let mut force_selection = false;
        for &parent_ci in &parents {
            if info(parent_ci).is_selected() {
                sel_count += 1;
            }
            if info(parent_ci).state() == ContentInfoState::Selected {
                force_selection = true;
            }
        }
        if sel_count == 0 {
            // Nothing depends on it.
            unselect(s, info(c).id());
            continue;
        }
        // Something manually selected depends directly on it.
        if force_selection {
            continue;
        }

        // Flood the dependency graph.
        parents = reverse_lookup_tree_dependency(c);

        // Anything manually selected keeps the graph.
        if parents
            .iter()
            .any(|&parent_ci| info(parent_ci).state() == ContentInfoState::Selected)
        {
            continue;
        }

        // Nothing depends on us: unselect the whole graph first, then check each
        // member's children. Doing that immediately would repeat this same search.
        for &parent in &parents {
            if info(parent).state() == ContentInfoState::Autoselected {
                unselect(s, info(parent).id());
            }
        }
        for &parent in &parents {
            check_dependency_state(s, get_content(info(parent).id()));
        }
    }
}

/// Construction of `_network_content_client`.
fn init(s: &Services) {
    let now = (s.tcp().now)();
    with(|c| c.last_activity = now);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_init(s: &Services) {
    init(s);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_connect(s: &Services) {
    connect(s);
}

/// `NetworkContentConnecter`: connect to the content server. It holds the one process-lifetime
/// table that every export takes.
#[derive(Debug)]
pub(crate) struct NetworkContentConnecter(*const Services);

impl NetworkContentConnecter {
    #[expect(unsafe_code, reason = "a reference to the process-lifetime table")]
    fn services(&self) -> &Services {
        // SAFETY: C++ passes every export the one table, which lives for the process.
        unsafe { &*self.0 }
    }

    /// `OnFailure`.
    pub(crate) fn on_failure(&self) {
        with(|c| c.is_connecting = false);
        on_connect(self.services(), false);
    }

    /// `OnConnect`.
    pub(crate) fn on_connect(&self, sock: Socket) {
        let s = self.services();
        (s.socket_open)(sock.to_service());
        let now = (s.tcp().now)();
        with(|c| {
            c.last_activity = now;
            c.is_connecting = false;
        });
        on_connect(s, true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_close(s: &Services) {
    close_connection(s);
}

fn cancel(s: &Services) {
    CANCELLED.store(true, Ordering::Relaxed);
    close_connection(s);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_cancel(s: &Services) {
    cancel(s);
}

fn send_receive(s: &Services) {
    if !(s.tcp().valid)(s.client) || with(|c| c.is_connecting) {
        return;
    }

    // Close the connection after inactivity; HTTP downloads can still be pending.
    if (s.tcp().now)() > with(|c| c.last_activity).wrapping_add(IDLE_TIMEOUT) {
        close_connection(s);
        return;
    }

    // Activity counts once a packet arrives, not on every attempt.
    if (s.tcp().can_send_receive)(s.client) && receive_packets(s) {
        let now = (s.tcp().now)();
        with(|c| c.last_activity = now);
    }

    if unsafe {
        tcp::send_packets(
            tcp::Context {
                services: s.tcp(),
                socket: s.client,
            },
            false,
        )
    } == tcp::Send::Close
    {
        close_connection(s);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_send_receive(s: &Services) {
    send_receive(s);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_request_type(s: &Services, kind: u8) {
    request_content_list_type(s, ContentType::from_underlying(kind));
}

/// # Safety
/// `ids` holds `count` readable IDs for the call; it may be null when empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_content_request_ids(
    s: &Services,
    ids: *const u32,
    count: usize,
) {
    let ids = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(ids.cast::<ContentID>(), count) }
    };
    request_content_list_ids(s, ids);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_request_vector(
    s: &Services,
    cv: *mut c_void,
    send_md5sum: bool,
) {
    request_content_list_vector(s, cv, send_md5sum);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_download(
    s: &Services,
    files: &mut u32,
    bytes: &mut u32,
    fallback: bool,
) {
    download_selected_content(s, files, bytes, fallback);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_request_queued(s: &Services) {
    request_queued_content_info(s);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_select(s: &Services, cid: u32) {
    select(s, ContentID::from_base(cid));
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_unselect(s: &Services, cid: u32) {
    unselect(s, ContentID::from_base(cid));
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_select_all(s: &Services) {
    select_all(s);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_select_upgrade(s: &Services) {
    select_upgrade(s);
}

fn unselect_all() {
    with(|c| {
        for &ci in &c.infos {
            let ci = info_mut(ci);
            if ci.is_selected() && ci.state() != ContentInfoState::AlreadyHere {
                ci.set_state(ContentInfoState::Unselected);
            }
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_unselect_all() {
    unselect_all();
}

fn toggle_selected_state(s: &Services, ci: *const ContentInfo) {
    match info(ci).state() {
        ContentInfoState::Selected | ContentInfoState::Autoselected => unselect(s, info(ci).id()),
        ContentInfoState::Unselected => select(s, info(ci).id()),
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_toggle(s: &Services, ci: *const ContentInfo) {
    toggle_selected_state(s, ci);
}

/// `ReverseLookupTreeDependency` into a native vector; its only caller passes it empty.
fn tree_dependency(s: &Services, tree: *mut c_void, child: *const ContentInfo) {
    for ci in reverse_lookup_tree_dependency(child.cast_mut()) {
        (s.tree_push)(tree, ci);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_tree(
    s: &Services,
    tree: *mut c_void,
    child: *const ContentInfo,
) {
    tree_dependency(s, tree, child);
}

fn clear(s: &Services) {
    let infos = with(|c| {
        c.requested.clear();
        c.queued.clear();
        c.reverse.clear();
        std::mem::take(&mut c.infos)
    });
    for ci in infos {
        (s.info_delete)(ci);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_clear(s: &Services) {
    clear(s);
}

/// The received records in order, for native iteration until the next mutation.
fn infos(count: &mut usize) -> *const *mut ContentInfo {
    with(|c| {
        *count = c.infos.len();
        c.infos.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_infos(count: &mut usize) -> *const *mut ContentInfo {
    infos(count)
}

fn add_callback(cb: *mut ContentCallback) {
    with(|c| {
        include(&mut c.callbacks, &cb);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_add_callback(cb: *mut ContentCallback) {
    add_callback(cb);
}

/// `callbacks.erase(find(cb))`; libstdc++ erasing `end()` drops the last element.
fn remove_callback(cb: *mut ContentCallback) {
    with(|c| match c.callbacks.iter().position(|&x| x == cb) {
        Some(index) => {
            c.callbacks.remove(index);
        }
        None => {
            c.callbacks.pop();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_content_remove_callback(cb: *mut ContentCallback) {
    remove_callback(cb);
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
