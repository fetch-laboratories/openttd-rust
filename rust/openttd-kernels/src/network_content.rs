/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ClientNetworkContentSocketHandler` of `network_content.cpp`, and `core/tcp_content.cpp`: the
//! metadata, the dependencies, the requests, the download and its files, the packets and the HTTP
//! transfers. Rust windows register [`ContentWindowCallbacks`]; `Callback::Native` remains for the
//! kept `#736` fixture (`tools/simulation/network-content-fixture.hpp`).
//!
//! The process-wide state is borrowed only inside [`with`]; every callback runs after that borrow
//! ends, because sockets, callbacks and errors can reenter these entries. The socket is a static of
//! its own, which only the functions of `network_tcp.rs` reach, by its address. The client owns the
//! records of its list and of the download by raw pointers, as the windows hold them too, until
//! [`clear`], the next download or [`shutdown`] deletes them.

use crate::address::NetworkAddress;
use crate::base_media_base::BaseSetKind;
use crate::base_media_func::has_set;
use crate::byte_strings::native_str_contains_ignore_case;
use crate::company_type::CompanyID;
use crate::console_cmds::content as console;
use crate::consumer::{self, SeparatorUsage};
use crate::container_func::include;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::tar;
use crate::fileio_func::{fio_get_directory, fio_remove};
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::fios::has_scenario;
use crate::game_state::{GameState, ServiceSlot};
use crate::gfx_type::TextColour;
use crate::http::{self, HttpCallback};
use crate::industrytype::NativeVec;
use crate::misc::steady_clock_nanoseconds;
use crate::network_config::{
    NETWORK_CONTENT_DESC_LENGTH, NETWORK_CONTENT_FILENAME_LENGTH, NETWORK_CONTENT_NAME_LENGTH,
    NETWORK_CONTENT_SERVER_PORT, NETWORK_CONTENT_TAG_LENGTH, NETWORK_CONTENT_URL_LENGTH,
    NETWORK_CONTENT_VERSION_LENGTH, TCP_MTU, network_content_mirror_uri_string,
    network_content_server_connection_string,
};
use crate::network_core;
use crate::network_tcp::{self as tcp, CloseConnection, NetworkTCPSocketHandler};
use crate::newgrf_config::{FindGRFConfigMode, find_grf_config};
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::AF_UNSPEC;
use crate::packet::{self, State as PacketState};
use crate::script_info::ScriptInfoKind;
use crate::script_scanner::has_script;
use crate::services::{ffi_slice, ffi_slice_mut};
use crate::services_assert::{native_assert, native_check};
use crate::session::{Frame, Services as Session};
use crate::stdio::FileHandle;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::{
    STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD, STR_CONTENT_ERROR_COULD_NOT_DOWNLOAD_FILE_NOT_WRITABLE,
    STR_CONTENT_ERROR_COULD_NOT_EXTRACT,
};
use crate::tcp_connect::{self, TCPConnecter};
use crate::tcp_content_type::{
    ContentID, ContentInfo, ContentInfoState, ContentType, PacketContentType,
    get_content_info_sub_dir,
};
use crate::timer_window::CoreTimeout;
use crate::window_func::close_window_by_id;
use crate::window_gui::WindowRef;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `zlib` is compiled in (`WITH_ZLIB`), required for content downloads.
pub const HAS_ZLIB: bool = cfg!(feature = "zlib");

/// The `ContentCallback` of a C++ fixture (`#736`).
pub struct ContentCallback {
    _private: [u8; 0],
}

/// Callbacks of a Rust content window (`ContentCallback`).
#[derive(Debug)]
pub struct ContentWindowCallbacks {
    /// `OnConnect(success)`.
    pub on_connect: fn(WindowRef, bool),
    /// `OnDisconnect()`.
    pub on_disconnect: fn(WindowRef),
    /// `OnReceiveContentInfo(ci)`.
    pub on_receive_content_info: fn(WindowRef, *const ContentInfo),
    /// `OnDownloadProgress(ci, bytes)`.
    pub on_download_progress: fn(WindowRef, *const ContentInfo, i32),
    /// `OnDownloadComplete(cid)`.
    pub on_download_complete: fn(WindowRef, ContentID),
}

impl ContentWindowCallbacks {
    /// No-op defaults; a window overrides only the callbacks it implements.
    pub const EMPTY: Self = Self {
        on_connect: |_, _| {},
        on_disconnect: |_| {},
        on_receive_content_info: |_, _| {},
        on_download_progress: |_, _, _| {},
        on_download_complete: |_, _| {},
    };
}

/// Who hears of what the client receives.
#[derive(Clone, Copy)]
enum Callback {
    /// A Rust window.
    Window(WindowRef, &'static ContentWindowCallbacks),
    /// A native fixture callback (`#736`).
    Native(*mut ContentCallback),
    /// `ConsoleContentCallback`.
    Console,
}

impl PartialEq for Callback {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Window(a, _), Self::Window(b, _)) => a == b,
            (Self::Native(a), Self::Native(b)) => a == b,
            (Self::Console, Self::Console) => true,
            _ => false,
        }
    }
}

impl Eq for Callback {}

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

crate::abi::service_table! {
    fn abi_service_table;
    /// The callbacks of the C++ windows.
    "OpenTTDContentServices" ["network_content"] => pub struct Services {
        pub complete: extern "C" fn(*mut ContentCallback, u32),
        pub connect: extern "C" fn(*mut ContentCallback, bool),
        pub disconnect: extern "C" fn(*mut ContentCallback),
        pub progress: extern "C" fn(*mut ContentCallback, *const ContentInfo, i32),
        pub receive: extern "C" fn(*mut ContentCallback, *const ContentInfo),
    }
}

/// The bound table; C++ binds it before `main`.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

#[expect(unsafe_code, reason = "a reference to the bound table")]
fn services() -> &'static Services {
    // SAFETY: The table that C++ binds lives for the process.
    unsafe { SERVICES.table() }
}

/// Bind the table for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_bind(table: *const Services) {
    SERVICES.exchange(table);
}

/// `ClientNetworkContentSocketHandler::IDLE_TIMEOUT`.
const IDLE_TIMEOUT: i64 = 60_000_000_000;
/// `CONTENT_QUEUE_TIMEOUT`: timeout after queueing content for it to try to be requested, in
/// milliseconds.
const CONTENT_QUEUE_TIMEOUT: i64 = 100;
/// `_request_queue_timeout`.
pub(crate) static REQUEST_QUEUE_TIMEOUT: CoreTimeout =
    CoreTimeout::new(CONTENT_QUEUE_TIMEOUT, request_queued_content_info);
/// `MAX_PACKETS_TO_RECEIVE`.
const MAX_PACKETS_TO_RECEIVE: i32 = 42;
/// We can only send a limited number of IDs in one packet. Its size and type
/// come first, then a uint16 count; the remaining bytes hold the IDs.
const MAX_CONTENT_IDS_PER_PACKET: usize =
    (TCP_MTU - size_of::<packet::PacketSize>() - size_of::<u8>() - size_of::<u16>())
        / size_of::<u32>();

struct Client {
    callbacks: Vec<Callback>,
    requested: Vec<ContentID>,
    queued: Vec<ContentID>,
    infos: Vec<*mut ContentInfo>,
    /// `reverse_dependency_map`: libstdc++'s `unordered_multimap::emplace` places a new
    /// element before its equal keys, so `equal_range` visits each key's parents newest first.
    reverse: BTreeMap<ContentID, Vec<ContentID>>,
    http_response: Vec<u8>,
    http_response_index: i32,
    /// Currently downloaded file.
    cur_file: Option<FileHandle>,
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
    cur_file: None,
    cur_info: std::ptr::null_mut(),
    is_connecting: false,
    last_activity: 0,
});
/// The `NetworkContentSocketHandler` of `_network_content_client`.
static SOCKET: GameState<NetworkTCPSocketHandler> =
    GameState::new(NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET));
/// `is_cancelled`, which [`HttpHandler`] gives the HTTP client.
static CANCELLED: AtomicBool = AtomicBool::new(false);

#[expect(unsafe_code, reason = "borrows the serialized client")]
fn with<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    // SAFETY: Serialized by the game-state mutex; callers end the borrow before any callback.
    f(unsafe { &mut *CLIENT.get() })
}

/// A live record; the original dereferences a null parent or dependency without a check.
#[expect(unsafe_code, reason = "borrows a live record")]
fn info<'a>(ci: *const ContentInfo) -> &'a ContentInfo {
    // SAFETY: Records stay live until `Clear` or a stub merge deletes them, as in the original.
    unsafe { ci.as_ref() }.expect("content record")
}
#[expect(unsafe_code, reason = "borrows a live record")]
fn info_mut<'a>(ci: *mut ContentInfo) -> &'a mut ContentInfo {
    // SAFETY: As `info`; no other Rust reference to the record is live.
    unsafe { ci.as_mut() }.expect("content record")
}

/// `std::make_unique<ContentInfo>(ci)`.
fn new_info(ci: ContentInfo) -> *mut ContentInfo {
    Box::into_raw(Box::new(ci))
}

/// `delete ci`.
#[expect(unsafe_code, reason = "takes back a record the client owns")]
fn delete_info(ci: *mut ContentInfo) {
    // SAFETY: The client owns the record, which `new_info` or the export for C++ made, and gives
    // it up here.
    drop(unsafe { Box::from_raw(ci) });
}

/// `_network_content_client` as a `NetworkTCPSocketHandler`.
fn socket() -> *mut NetworkTCPSocketHandler {
    SOCKET.get()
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

fn notify(each: impl Fn(Callback)) {
    // A callback may add callbacks or remove itself.
    let mut i = 0;
    while let Some(cb) = with(|c| c.callbacks.get(i).copied()) {
        each(cb);
        if with(|c| c.callbacks.get(i) == Some(&cb)) {
            i += 1;
        }
    }
}

fn on_connect(success: bool) {
    notify(|cb| match cb {
        Callback::Window(w, cbs) => (cbs.on_connect)(w, success),
        Callback::Native(cb) => (services().connect)(cb, success),
        Callback::Console => console::on_connect(success),
    });
}
fn on_disconnect() {
    notify(|cb| match cb {
        Callback::Window(w, cbs) => (cbs.on_disconnect)(w),
        Callback::Native(cb) => (services().disconnect)(cb),
        Callback::Console => console::on_disconnect(),
    });
}
fn on_receive_content_info(ci: *const ContentInfo) {
    notify(|cb| match cb {
        Callback::Window(w, cbs) => (cbs.on_receive_content_info)(w, ci),
        Callback::Native(cb) => (services().receive)(cb, ci),
        Callback::Console => {}
    });
}
fn on_download_progress(ci: *const ContentInfo, bytes: i32) {
    notify(|cb| match cb {
        Callback::Window(w, cbs) => (cbs.on_download_progress)(w, ci, bytes),
        Callback::Native(cb) => (services().progress)(cb, ci, bytes),
        Callback::Console => {}
    });
}
fn on_download_complete(cid: ContentID) {
    let ci = get_content(cid);
    if !ci.is_null() {
        info_mut(ci).set_state(ContentInfoState::AlreadyHere);
    }
    notify(|cb| match cb {
        Callback::Window(w, cbs) => (cbs.on_download_complete)(w, cid),
        Callback::Native(cb) => (services().complete)(cb, cid.base()),
        Callback::Console => console::on_download_complete(cid),
    });
}

#[expect(unsafe_code, reason = "a packet of the content socket")]
fn new_packet(kind: PacketContentType, limit: usize) -> PacketState {
    // SAFETY: The handler is that of the static socket, which is live and stays where it is.
    unsafe { packet::new_outgoing(tcp::handler(socket()), kind.to_underlying(), limit) }
}
fn send_packet(p: PacketState) {
    tcp::send_packet(socket(), p);
}

#[expect(unsafe_code, reason = "reads the packet being handled")]
fn recv_string(
    p: *mut PacketState,
    length: usize,
    settings: StringValidationSettings,
) -> NativeVec<u8> {
    let mut text = Vec::new();
    // SAFETY: The packet being handled, which nothing else borrows.
    unsafe {
        packet::recv_string_into(p, length, settings, |bytes| text.extend_from_slice(bytes));
    }
    NativeVec::from_vec(text)
}

/// `ClientNetworkContentSocketHandler::Connect`: connect to the content server.
pub fn connect() {
    if tcp::is_connected(socket()) || with(|c| c.is_connecting) {
        return;
    }
    CANCELLED.store(false, Ordering::Relaxed);
    with(|c| c.is_connecting = true);
    tcp_connect::create_bound(
        &network_content_server_connection_string(),
        NETWORK_CONTENT_SERVER_PORT,
        NetworkAddress::default(),
        AF_UNSPEC,
        NetworkContentConnecter,
    );
}

fn close_connection() {
    tcp::close_connection(socket());
    if !tcp::is_connected(socket()) {
        return;
    }
    tcp::close_socket(socket());
    on_disconnect();
}

#[expect(unsafe_code, reason = "reads the packet being handled")]
fn handle_packet(p: *mut PacketState) -> bool {
    // SAFETY: The packet being handled, which nothing else borrows.
    let kind = PacketContentType::from_underlying(unsafe { packet::recv_uint8(p) });
    let quit = network_core::has_client_quit(tcp::handler(socket()));
    match if quit {
        PacketContentType::PACKET_CONTENT_END
    } else {
        kind
    } {
        PacketContentType::PACKET_CONTENT_SERVER_INFO => receive_server_info(p),
        PacketContentType::PACKET_CONTENT_SERVER_CONTENT => receive_server_content(p),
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

/// `ReceivePacket`, with this owner's virtual close.
fn receive_packet() -> Option<PacketState> {
    tcp::receive_packet(socket()).unwrap_or_else(|CloseConnection| {
        close_connection();
        None
    })
}

/// `NetworkContentSocketHandler::ReceivePackets`: a bounded batch per call.
fn receive_packets() -> bool {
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
        let Some(mut p) = receive_packet() else {
            break;
        };
        if !handle_packet(&raw mut p) {
            return true;
        }
    }
    i != MAX_PACKETS_TO_RECEIVE - 1
}

#[expect(unsafe_code, reason = "reads the packet being handled")]
fn receive_server_info(p: *mut PacketState) -> bool {
    let mut ci = ContentInfo::default();
    // SAFETY: The packet being handled, which nothing else borrows.
    unsafe {
        ci.r#type = packet::recv_uint8(p);
        ci.id = packet::recv_uint32(p);
        ci.filesize = packet::recv_uint32(p);
    }
    let plain =
        StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);
    ci.name = recv_string(p, NETWORK_CONTENT_NAME_LENGTH, plain);
    ci.version = recv_string(p, NETWORK_CONTENT_VERSION_LENGTH, plain);
    ci.url = recv_string(p, NETWORK_CONTENT_URL_LENGTH, plain);
    let multiline =
        plain | StringValidationSettings::from_element(StringValidationSetting::AllowNewline);
    ci.description = recv_string(p, NETWORK_CONTENT_DESC_LENGTH, multiline);
    // SAFETY: As above.
    unsafe {
        ci.unique_id = packet::recv_uint32(p);
        (&mut *p).recv_bytes(&mut ci.md5sum);
    }
    // SAFETY: As above.
    let dependency_count = unsafe { packet::recv_uint8(p) };
    for _ in 0..dependency_count {
        // SAFETY: As above.
        let dependency = unsafe { packet::recv_uint32(p) };
        ci.dependencies.push(dependency);
        let (dependency, parent) = (ContentID::from_base(dependency), ci.id());
        with(|c| c.reverse.entry(dependency).or_default().push(parent));
    }
    // SAFETY: As above.
    let tag_count = unsafe { packet::recv_uint8(p) };
    for _ in 0..tag_count {
        ci.tags
            .push(recv_string(p, NETWORK_CONTENT_TAG_LENGTH, plain));
    }

    if !ci.is_valid() {
        close_connection();
        return false;
    }

    let proc = HasContent::for_content_type(ci.r#type());
    if let Some(proc) = proc {
        if proc.has_content(&ci, true) {
            ci.set_state(ContentInfoState::AlreadyHere);
        } else {
            ci.set_state(ContentInfoState::Unselected);
            if proc.has_content(&ci, false) {
                ci.upgrade = true;
            }
        }
    } else {
        ci.set_state(ContentInfoState::Unselected);
    }

    // Something we do not have with file size 0 does not exist in the system.
    if ci.state() == ContentInfoState::Unselected && ci.filesize == 0 {
        ci.set_state(ContentInfoState::DoesNotExist);
    }

    // Do we already have a stub for this?
    let stub = with(|c| {
        c.infos.iter().copied().find(|&ici| {
            let (old, new) = (info(ici), &ci);
            old.r#type() == new.r#type()
                && old.unique_id == new.unique_id
                && new.md5sum == old.md5sum
        })
    });
    if let Some(ici) = stub {
        // Preserve the name if possible.
        if ci.name.is_empty() {
            ci.name.clone_from(&info(ici).name);
        }
        if info(ici).is_selected() {
            ci.set_state(info(ici).state());
        }
        // The content window may have selected the stub, so we cannot delete it.
        // Keep its address and take the new values, except those just preserved.
        *info_mut(ici) = ci;
        on_receive_content_info(ici);
        return true;
    }

    // Missing content info is not listed.
    if ci.filesize == 0 {
        return true;
    }

    let ci = new_info(ci);
    with(|c| c.infos.push(ci));

    // Incoming data means that dependencies might need reconsideration.
    for parent in reverse_lookup_tree_dependency(ci) {
        check_dependency_state(parent);
    }

    on_receive_content_info(ci);
    true
}

/// `RequestContentList(type)`: request the content list of a type (or all types for
/// `CONTENT_TYPE_END`).
pub fn request_content_list_type(kind: ContentType) {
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
            request_content_list_type(kind);
        }
        return;
    }

    connect();

    let mut p = new_packet(
        PacketContentType::PACKET_CONTENT_CLIENT_INFO_LIST,
        crate::network_config::COMPAT_MTU,
    );
    p.send_uint8(kind.to_underlying());
    p.send_uint32(0xffff_ffff);
    p.send_uint8(1);
    p.send_string(b"vanilla");
    p.send_string(crate::rev::revision(crate::services_assert::shared()).content_version());
    // Patchpacks can extend this list with a branch name and version. The BaNaNaS
    // metadata compatibility list filters that branch; web-interface listing is
    // requested through an issue at https://github.com/OpenTTD/bananas-api.
    // For example: Send_string("patchpack"), Send_string(patchpack_content_version).
    send_packet(p);
}

fn request_content_list_ids(content_ids: &[ContentID]) {
    if content_ids.is_empty() {
        return;
    }

    connect();

    for chunk in content_ids.chunks(MAX_CONTENT_IDS_PER_PACKET) {
        let mut p = new_packet(PacketContentType::PACKET_CONTENT_CLIENT_INFO_ID, TCP_MTU);
        #[allow(clippy::cast_possible_truncation)]
        p.send_uint16(chunk.len() as u16);
        for &id in chunk {
            p.send_uint32(id.base());
        }
        send_packet(p);
    }
}

/// `RequestContentList(cv, send_md5sum)`: request the content list for a list of content infos,
/// whose IDs the server does not have to know. The client takes the records that it does not know,
/// and leaves null in their places.
fn request_content_list_vector(infos: &mut [*mut ContentInfo], send_md5sum: bool) {
    connect();

    let count = infos.len();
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
    let mut p = new_packet(kind, TCP_MTU);
    #[allow(clippy::cast_possible_truncation)]
    p.send_uint8(count as u8);
    for &mut ci in &mut *infos {
        let ci = info(ci);
        p.send_uint8(ci.r#type);
        p.send_uint32(ci.unique_id);
        if send_md5sum {
            p.send_bytes(&ci.md5sum);
        }
    }
    send_packet(p);

    for place in infos {
        let ci = info(*place);
        let found = with(|c| {
            c.infos.iter().any(|&ci2| {
                let ci2 = info(ci2);
                ci.r#type() == ci2.r#type()
                    && ci.unique_id == ci2.unique_id
                    && (!send_md5sum || ci.md5sum == ci2.md5sum)
            })
        });
        if !found {
            let owned = std::mem::replace(place, std::ptr::null_mut());
            with(|c| c.infos.push(owned));
        }
    }
}

/// `RequestContentList(cv, send_md5sum)` for Rust callers passing owned [`ContentInfo`] records.
/// The client takes records it does not know and drops any remaining duplicates.
pub fn request_content_list_infos(infos: Vec<ContentInfo>, send_md5sum: bool) {
    let mut raw: Vec<*mut ContentInfo> = infos
        .into_iter()
        .map(|ci| Box::into_raw(Box::new(ci)))
        .collect();
    request_content_list_vector(&mut raw, send_md5sum);
    for ptr in raw {
        if !ptr.is_null() {
            delete_info(ptr);
        }
    }
}

/// `DownloadSelectedContent`: start downloading all selected content, writing file and byte
/// totals into `files` and `bytes`.
pub fn download_selected_content(files: &mut u32, bytes: &mut u32, fallback: bool) {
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
        download_selected_content_fallback(&content);
    } else {
        download_selected_content_http(&content);
    }
}

fn download_selected_content_http(content: &[ContentID]) {
    let mut content_request = String::new();
    for id in content {
        let _ = writeln!(content_request, "{}", id.base());
    }

    with(|c| c.http_response_index = -1);

    let uri = network_content_mirror_uri_string();
    http::connect(&uri, Box::new(HttpHandler), content_request.into_bytes());
}

fn download_selected_content_fallback(content: &[ContentID]) {
    connect();

    for chunk in content.chunks(MAX_CONTENT_IDS_PER_PACKET) {
        let mut p = new_packet(PacketContentType::PACKET_CONTENT_CLIENT_CONTENT, TCP_MTU);
        #[allow(clippy::cast_possible_truncation)]
        p.send_uint16(chunk.len() as u16);
        for &id in chunk {
            p.send_uint32(id.base());
        }
        send_packet(p);
    }
}

/// `cur_info = std::make_unique<ContentInfo>()`.
fn replace_cur_info() -> *mut ContentInfo {
    let info = new_info(ContentInfo::default());
    let old = with(|c| std::mem::replace(&mut c.cur_info, info));
    if !old.is_null() {
        delete_info(old);
    }
    info
}

/// Whether a download has its file open.
fn is_file_open() -> bool {
    with(|c| c.cur_file.is_some())
}

/// `cur_file.reset()`.
fn close_file() {
    with(|c| c.cur_file = None);
}

/// `fwrite` to the current file, which the original does not check: it has one here.
fn write_file(data: &[u8]) -> usize {
    with(|c| c.cur_file.as_mut().map_or(0, |file| file.write(data)))
}

/// `GetFullFilename`: determine the full filename of a piece of content information. `compressed`
/// is whether the filename should end with .gz. `None` when no filename could be made.
fn get_full_filename(ci: &ContentInfo, compressed: bool) -> Option<Vec<u8>> {
    let dir = get_content_info_sub_dir(ci.r#type());
    if dir == Subdirectory::NO_DIRECTORY {
        return None;
    }

    let mut buf = fio_get_directory(Searchpath::SP_AUTODOWNLOAD_DIR, dir);
    buf.extend_from_slice(&ci.filename);
    buf.extend_from_slice(if compressed { b".tar.gz" } else { b".tar" });
    Some(buf)
}

/// `GunzipFile`: gunzip a given file. `ci` is the container with the filename. Returns true if the
/// gunzip completed. A game without zlib registers no `content` command, and downloads nothing.
fn gunzip_file(archive: &[u8], tar: &[u8]) -> bool {
    #[cfg(not(feature = "zlib"))]
    {
        let _ = (archive, tar);
        crate::services_assert::not_reached()
    }

    #[cfg(feature = "zlib")]
    {
        use crate::zlib::{GzFile, Status};

        /* Need to open the file with fopen() to support non-ASCII on Windows. */
        let Some(ftmp) = FileHandle::open(archive, b"rb") else {
            return false;
        };
        /* Duplicate the handle, and close the FILE*, to avoid double-closing the handle later. */
        let fin = GzFile::duplicate(&ftmp);
        drop(ftmp);

        let fout = FileHandle::open(tar, b"wb");

        let (Some(mut fin), Some(mut fout)) = (fin, fout) else {
            return false;
        };
        let mut buff = [0; 8192];
        let ret = loop {
            let read = fin.read(&mut buff);
            if read == 0 {
                /* If gzread() returns 0, either the end-of-file has been
                 * reached or an underlying read error has occurred.
                 *
                 * gzeof() can't be used, because:
                 * 1.2.5 - it is safe, 1 means 'everything was OK'
                 * 1.2.3.5, 1.2.4 - 0 or 1 is returned 'randomly'
                 * 1.2.3.3 - 1 is returned for truncated archive
                 *
                 * So we use gzerror(). When proper end of archive
                 * has been reached, then:
                 * errnum == Z_STREAM_END in 1.2.3.3,
                 * errnum == 0 in 1.2.4 and 1.2.5 */
                break matches!(fin.error(), Status::OK | Status::STREAM_END);
            }
            /* If gzread() returns -1, there was an error in archive */
            let Ok(read) = usize::try_from(read) else {
                break false;
            };
            if fout.write(&buff[..read]) != read {
                break false;
            }
            /* DO NOT DO THIS! It will fail to detect broken archive with 1.2.3.3!
             * if (read < sizeof(buff)) break; */
        };
        // The archive closes before what was read from it.
        drop(fin);
        drop(fout);
        ret
    }
}

/// Gunzip the downloaded file, remove the archive, make its tar known and extract music, as
/// `AfterDownload` does. Returns whether the archive was extracted.
fn extract_download(ci: &ContentInfo) -> bool {
    let (Some(archive), Some(fname)) = (get_full_filename(ci, true), get_full_filename(ci, false))
    else {
        return false;
    };
    if !gunzip_file(&archive, &fname) {
        return false;
    }
    fio_remove(&archive);

    tar::add_file(get_content_info_sub_dir(ci.r#type()), &fname);

    if ci.r#type() == ContentType::CONTENT_TYPE_BASE_MUSIC {
        /* Music can't be in a tar. So extract the tar! */
        tar::extract_tar(&fname, Subdirectory::BASESET_DIR);
        fio_remove(&fname);
    }

    true
}

#[expect(unsafe_code, reason = "reads the packet being handled")]
fn receive_server_content(p: *mut PacketState) -> bool {
    if is_file_open() {
        return receive_content_data(p);
    }
    {
        // Without an open file this is the first packet, with metadata.
        let ci = replace_cur_info();
        // SAFETY: The packet being handled, which nothing else borrows.
        unsafe {
            info_mut(ci).r#type = packet::recv_uint8(p);
            info_mut(ci).id = packet::recv_uint32(p);
            info_mut(ci).filesize = packet::recv_uint32(p);
        }
        let plain = StringValidationSettings::from_element(
            StringValidationSetting::ReplaceWithQuestionMark,
        );
        info_mut(ci).filename = recv_string(p, NETWORK_CONTENT_FILENAME_LENGTH, plain);

        if !before_download() {
            close_connection();
            return false;
        }
    }
    true
}

/// A data packet of the open download.
#[expect(unsafe_code, reason = "reads the packet being handled")]
fn receive_content_data(p: *mut PacketState) -> bool {
    {
        // With an open file the packet holds downloaded data.
        // SAFETY: The packet being handled, which nothing else borrows.
        #[allow(clippy::cast_possible_wrap)]
        let to_read = unsafe { (*p).remaining() } as isize;
        if to_read != 0 && transfer_out(p) != to_read {
            show_not_writable();
            close_connection();
            close_file();
            return false;
        }

        let ci = with(|c| c.cur_info);
        #[allow(clippy::cast_possible_truncation)]
        on_download_progress(ci, to_read as i32);

        if to_read == 0 {
            after_download();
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
#[expect(unsafe_code, reason = "reads the packet being handled")]
fn transfer_out(p: *mut PacketState) -> isize {
    let write = |data, amount| {
        // SAFETY: The packet's next bytes, which live for the call.
        let data = unsafe { ffi_slice(data, amount) };
        #[expect(
            clippy::cast_possible_wrap,
            reason = "at most the size of a packet, as `ssize_t`"
        )]
        Ok::<_, Infallible>(write_file(data) as isize)
    };
    // SAFETY: The packet being handled, which nothing else borrows.
    let Ok(bytes) = unsafe { packet::transfer_out_with_limit(p, write, usize::MAX) };
    bytes
}

fn before_download() -> bool {
    let ci = with(|c| c.cur_info);
    if !info(ci).is_valid() {
        with(|c| c.cur_info = std::ptr::null_mut());
        delete_info(ci);
        return false;
    }

    // A nonzero file size means a download.
    let is_open = || {
        let Some(filename) = get_full_filename(info(ci), true) else {
            return false;
        };
        let file = FileHandle::open(&filename, b"wb");
        with(|c| c.cur_file = file);
        is_file_open()
    };
    if info(ci).filesize != 0 && !is_open() {
        show_not_writable();
        return false;
    }
    true
}

fn after_download() {
    // Reading nothing marks the end of the stream; extract the archive and make it known.
    close_file();

    let ci = with(|c| c.cur_info);
    if extract_download(info(ci)) {
        on_download_complete(info(ci).id());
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
struct HttpHandler;

impl HttpCallback for HttpHandler {
    fn on_failure(&self) {
        on_failure();
    }

    fn on_receive_data(&self, data: Option<&[u8]>) {
        on_receive_data(data);
    }

    fn is_cancelled(&self) -> bool {
        CANCELLED.load(Ordering::Relaxed)
    }
}

/// `OnFailure`, also called to clean up after the last HTTP download.
fn on_failure() {
    with(|c| {
        c.http_response = Vec::new();
        c.http_response_index = -2;
    });

    if is_file_open() {
        let ci = with(|c| c.cur_info);
        on_download_progress(ci, -1);
        close_file();
    }

    // On failure the rest downloads through the fallback protocol.
    if !CANCELLED.load(Ordering::Relaxed) {
        let (mut files, mut bytes) = (0, 0);
        download_selected_content(&mut files, &mut bytes, true);
    }
}

/// `OnReceiveData`: `data` is `None` when all data has been received.
fn on_receive_data(data: Option<&[u8]>) {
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
        if write_file(data) == data.len() {
            let ci = with(|c| c.cur_info);
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            /* Just received the data. */
            on_download_progress(ci, data.len() as i32);
        } else {
            /* Writing failed somehow, let try via the old method. */
            on_failure();
        }

        /* Nothing more to do now. */
        return;
    }

    if is_file_open() {
        /* We've finished downloading a file. */
        after_download();
    }

    #[allow(clippy::cast_sign_loss)]
    if with(|c| c.http_response_index as u32 as usize >= c.http_response.len()) {
        /* It's not a real failure, but if there's
         * nothing more to download it helps with
         * cleaning up the stuff we allocated. */
        on_failure();
        return;
    }

    /* When we haven't opened a file this must be our first packet with metadata. */
    let ci = replace_cur_info();
    if parse_response_line(ci).is_none() {
        on_failure();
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
#[expect(
    unsafe_code,
    reason = "borrows the response that the loop leaves alone"
)]
fn parse_response_line(ci: *mut ContentInfo) -> Option<()> {
    // Nothing below touches the response, so its buffer stays put for the loop.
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
        info_mut(ci).filename = NativeVec::from_vec(filename.to_vec());

        /* Request the next file. */
        if !before_download() {
            return None;
        }

        // A copy: a request that fails at once frees the response that the URL is part of.
        let url = url.to_vec();
        http::connect(&url, Box::new(HttpHandler), Vec::new());
        return Some(());
    }
}

fn download_content_info(cid: ContentID) {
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
    REQUEST_QUEUE_TIMEOUT.reset();
}

fn request_queued_content_info() {
    if with(|c| c.queued.is_empty()) {
        return;
    }

    // Wait until data briefly stops arriving before making the request.
    if steady_clock_nanoseconds()
        <= with(|c| c.last_activity).wrapping_add(CONTENT_QUEUE_TIMEOUT * 1_000_000)
    {
        REQUEST_QUEUE_TIMEOUT.reset();
        return;
    }

    // Move the queue locally so more IDs can be queued for later.
    let queue = with(|c| {
        let mut queue = std::mem::take(&mut c.queued);
        // Remove IDs received since the request was queued.
        queue.retain(|&id| !c.infos.iter().any(|&ci| info(ci).id() == id));
        queue
    });

    request_content_list_ids(&queue);
}

/// `Select`: select content by `cid` and its dependencies.
pub fn select(cid: ContentID) {
    let ci = get_content(cid);
    if ci.is_null() || info(ci).state() != ContentInfoState::Unselected {
        return;
    }
    info_mut(ci).set_state(ContentInfoState::Selected);
    check_dependency_state(ci);
}

pub(crate) fn unselect(cid: ContentID) {
    let ci = get_content(cid);
    if ci.is_null() || !info(ci).is_selected() {
        return;
    }
    info_mut(ci).set_state(ContentInfoState::Unselected);
    check_dependency_state(ci);
}

/// `SelectAll`: select everything we can select.
pub fn select_all() {
    let mut i = 0;
    while let Some(ci) = with(|c| c.infos.get(i).copied()) {
        i += 1;
        if info(ci).state() == ContentInfoState::Unselected {
            info_mut(ci).set_state(ContentInfoState::Selected);
            check_dependency_state(ci);
        }
    }
}

/// `SelectUpgrade`: select everything that's an update for something we've got.
pub fn select_upgrade() {
    let mut i = 0;
    while let Some(ci) = with(|c| c.infos.get(i).copied()) {
        i += 1;
        if info(ci).state() == ContentInfoState::Unselected && info(ci).upgrade {
            info_mut(ci).set_state(ContentInfoState::Selected);
            check_dependency_state(ci);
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

fn dependency_at(ci: *const ContentInfo, index: usize) -> Option<ContentID> {
    let dependency = info(ci).dependencies.get(index);
    dependency.map(|&id| ContentID::from_base(id))
}

fn check_dependency_state(ci: *mut ContentInfo) {
    if info(ci).is_selected() || info(ci).state() == ContentInfoState::AlreadyHere {
        // Selection is easy: walk all children and mark them autoselected. This records
        // automatic selection so removing a dependency can unselect them.
        let mut k = 0;
        while let Some(dependency) = dependency_at(ci, k) {
            k += 1;
            let c = get_content(dependency);
            if c.is_null() {
                download_content_info(dependency);
            } else if info(c).state() == ContentInfoState::Unselected {
                info_mut(c).set_state(ContentInfoState::Autoselected);
                check_dependency_state(c);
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
        unselect(info(c).id());
    }

    let mut k = 0;
    while let Some(dependency) = dependency_at(ci, k) {
        k += 1;
        let c = get_content(dependency);
        if c.is_null() {
            download_content_info(dependency);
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
            unselect(info(c).id());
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
                unselect(info(parent).id());
            }
        }
        for &parent in &parents {
            check_dependency_state(get_content(info(parent).id()));
        }
    }
}

/// The destruction of `_network_content_client` at exit, in the order of its members: no callback
/// hears of it.
pub(crate) fn shutdown() {
    let cur_info = with(|c| std::mem::replace(&mut c.cur_info, std::ptr::null_mut()));
    if !cur_info.is_null() {
        delete_info(cur_info);
    }
    close_file();
    with(|c| {
        c.http_response = Vec::new();
        c.reverse = BTreeMap::new();
    });
    for ci in with(|c| std::mem::take(&mut c.infos)) {
        delete_info(ci);
    }
    with(|c| {
        c.queued = Vec::new();
        c.requested = Vec::new();
        c.callbacks = Vec::new();
    });
    SOCKET.put(NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET));
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_connect() {
    connect();
}

/// `NetworkContentConnecter`: connect to the content server.
#[derive(Debug)]
struct NetworkContentConnecter;

impl TCPConnecter for NetworkContentConnecter {
    fn on_failure(&self) {
        with(|c| c.is_connecting = false);
        on_connect(false);
    }

    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        native_assert!(!tcp::is_connected(socket()));
        tcp::set_sock(socket(), s);
        network_core::reopen(tcp::handler(socket()));
        let now = steady_clock_nanoseconds();
        with(|c| {
            c.last_activity = now;
            c.is_connecting = false;
        });
        on_connect(true);
        Ok(())
    }
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_close() {
    close_connection();
}

/// `Cancel`: cancel the current download and close the connection.
pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
    close_connection();
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_cancel() {
    cancel();
}

/// `ClientNetworkContentSocketHandler::SendReceive`: check whether we received/can send some data
/// from/to the content server and when that's the case handle it appropriately.
pub(crate) fn send_receive() {
    if !tcp::is_connected(socket()) || with(|c| c.is_connecting) {
        return;
    }

    // Close the connection after inactivity; HTTP downloads can still be pending.
    if steady_clock_nanoseconds() > with(|c| c.last_activity).wrapping_add(IDLE_TIMEOUT) {
        close_connection();
        return;
    }

    // Activity counts once a packet arrives, not on every attempt.
    if tcp::can_send_receive(socket()) && receive_packets() {
        let now = steady_clock_nanoseconds();
        with(|c| c.last_activity = now);
    }

    if tcp::send_packets(socket(), false) == Err(CloseConnection) {
        close_connection();
    }
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_request_type(kind: u8) {
    request_content_list_type(ContentType::from_underlying(kind));
}

/// # Safety
/// `ids` holds `count` readable IDs for the call; it may be null when empty.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_content_request_ids(ids: *const ContentID, count: usize) {
    // SAFETY: This function's contract.
    request_content_list_ids(unsafe { ffi_slice(ids, count) });
}

/// # Safety
/// `infos` is an array of `count` initialized pointers that nothing else reads or writes during the
/// call. Each names a live record of its own that `openttd_rust_content_info_new` made and the caller owns.
/// The caller gives up each record whose place holds null afterwards, and keeps the others.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_content_request_vector(
    infos: *mut *mut ContentInfo,
    count: usize,
    send_md5sum: bool,
) {
    // SAFETY: This function's contract.
    request_content_list_vector(unsafe { ffi_slice_mut(infos, count) }, send_md5sum);
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_download(files: &mut u32, bytes: &mut u32, fallback: bool) {
    download_selected_content(files, bytes, fallback);
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_select(cid: u32) {
    select(ContentID::from_base(cid));
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_unselect(cid: u32) {
    unselect(ContentID::from_base(cid));
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_select_all() {
    select_all();
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_select_upgrade() {
    select_upgrade();
}

/// `UnselectAll`: unselect all content that is not already here.
pub fn unselect_all() {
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
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_unselect_all() {
    unselect_all();
}

/// `ToggleSelectedState`: toggle the selection state of a live content record.
pub fn toggle_selected_state(ci: *const ContentInfo) {
    match info(ci).state() {
        ContentInfoState::Selected | ContentInfoState::Autoselected => unselect(info(ci).id()),
        ContentInfoState::Unselected => select(info(ci).id()),
        _ => {}
    }
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_toggle(ci: *const ContentInfo) {
    toggle_selected_state(ci);
}

/// `ReverseLookupTreeDependency` for Rust callers: returns `child` and every content record that
/// depends on it directly or transitively.
#[must_use]
pub fn reverse_lookup_tree_dependency_const(child: *const ContentInfo) -> Vec<*const ContentInfo> {
    reverse_lookup_tree_dependency(child.cast_mut())
        .into_iter()
        .map(<*mut ContentInfo>::cast_const)
        .collect()
}

/// `ReverseLookupTreeDependency` for the fixture: `push` gets `tree` and each record.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_tree(
    tree: *mut std::ffi::c_void,
    child: *const ContentInfo,
    push: extern "C" fn(*mut std::ffi::c_void, *const ContentInfo),
) {
    for ci in reverse_lookup_tree_dependency(child.cast_mut()) {
        push(tree, ci);
    }
}

/// `Clear`: drop all received content records and queued requests.
pub fn clear() {
    let infos = with(|c| {
        c.requested.clear();
        c.queued.clear();
        c.reverse.clear();
        std::mem::take(&mut c.infos)
    });
    for ci in infos {
        delete_info(ci);
    }
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_clear() {
    clear();
}

/// Which records the console lists.
#[derive(Clone, Copy)]
pub(crate) enum Listed<'a> {
    All,
    /// Those selected, by a player or as a dependency.
    Selected,
    /// Those whose name contains this.
    Named(&'a [u8]),
}

/// The console's line, with its colour, for the next listed record from this place on, which moves
/// behind it. The line is made here, so that no record is borrowed while it is printed.
pub(crate) fn next_listed(place: &mut usize, listed: Listed<'_>) -> Option<(TextColour, Vec<u8>)> {
    with(|c| {
        while let Some(&ci) = c.infos.get(*place) {
            *place += 1;
            let ci = info(ci);
            let is_listed = match listed {
                Listed::All => true,
                Listed::Selected => matches!(
                    ci.state(),
                    ContentInfoState::Selected | ContentInfoState::Autoselected
                ),
                Listed::Named(filter) => native_str_contains_ignore_case(&ci.name, filter),
            };
            if is_listed {
                return Some(crate::console_cmds::content::content_state(ci));
            }
        }
        None
    })
}

/// Run `f` with the slice of received content records in order (`ClientNetworkContentSocketHandler::Info`).
/// `f` must not reenter the content client.
pub fn with_infos<R>(f: impl FnOnce(&[*mut ContentInfo]) -> R) -> R {
    with(|c| f(&c.infos))
}

/// The received records in order, for native iteration until the next mutation.
fn infos(count: &mut usize) -> *const *mut ContentInfo {
    with(|c| {
        *count = c.infos.len();
        c.infos.as_ptr()
    })
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_infos(count: &mut usize) -> *const *mut ContentInfo {
    infos(count)
}

/// Add a Rust window's callbacks (`ClientNetworkContentSocketHandler::AddCallback`).
pub fn add_window_callback(w: WindowRef, callbacks: &'static ContentWindowCallbacks) {
    let cb = Callback::Window(w, callbacks);
    with(|c| {
        include(&mut c.callbacks, &cb);
    });
}

/// Remove a Rust window's callbacks (`ClientNetworkContentSocketHandler::RemoveCallback`).
pub fn remove_window_callback(w: WindowRef) {
    let cb = Callback::Window(w, &ContentWindowCallbacks::EMPTY);
    with(|c| match c.callbacks.iter().position(|&x| x == cb) {
        Some(index) => {
            c.callbacks.remove(index);
        }
        None => {
            c.callbacks.pop();
        }
    });
}

/// Add `ConsoleContentCallback` to this class.
pub(crate) fn add_console_callback() {
    with(|c| {
        include(&mut c.callbacks, &Callback::Console);
    });
}

fn add_callback(cb: *mut ContentCallback) {
    let cb = Callback::Native(cb);
    with(|c| {
        include(&mut c.callbacks, &cb);
    });
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_add_callback(cb: *mut ContentCallback) {
    add_callback(cb);
}

/// `callbacks.erase(find(cb))`; libstdc++ erasing `end()` drops the last element.
fn remove_callback(cb: *mut ContentCallback) {
    let cb = Callback::Native(cb);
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
#[expect(unsafe_code, reason = "an export C++ calls by name")]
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
