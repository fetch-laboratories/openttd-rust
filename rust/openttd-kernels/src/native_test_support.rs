/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native evidence bridges, linked by `openttd_test` and the fixture-only game
//! adapters. Each export hands a native fixture one production Rust function.
//!
//! # Safety
//! Fixtures run serialized. Every pointer, record and table an export receives
//! is live for the call; a `*mut` or `&mut` argument is borrowed exclusively
//! for the call, and a `*const` or `&` table is not mutated during it. An
//! export states its own `# Safety` only where it adds a condition.
#![allow(unsafe_code)]
use crate::base_station_base::BaseStation;
use crate::clear_map::{
    ClearGround, get_clear_counter, get_clear_density, get_fence, get_field_type,
    get_industry_index_of_field, is_clear_ground, is_snow_tile, require_field,
};
use crate::direction_type::DiagDirection;
use crate::error::WarningLevel;
use crate::fileio_type::{DetailedFileType, SaveLoadOperation, Subdirectory};
use crate::genworld::GWAbortProc;
use crate::gfx_type::SpriteType;
use crate::landscape_generation::GenerationServices;
use crate::map_func::{MapStorage, TileTypeAccess, World};
use crate::movement::native_test_support::{MapLeafOracle, map_read_probe};
use crate::openttd::GameMode;
use crate::services::{ByteSpan, Services};
use crate::session::LoadInput;
use crate::strings_type::EncodedString;
use crate::tile_type::{TileIndex, TileType};
use crate::tree_map::{
    get_tree_count, get_tree_density, get_tree_ground, get_tree_growth, get_tree_type,
};
use std::sync::OnceLock;

/// `CommandCost(message)` into `out` through the production cost writer, for the native
/// observation that the `error` callback receives all 32 bits of a string.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_command_cost_error(
    costs: &crate::services::CommandCostServices,
    out: *mut crate::services::CommandCost,
    message: u32,
) {
    crate::services::Cost(out, costs).error(crate::strings_type::StringID::from_base(message));
}

/// `SafeLoad(filename, fop, dft, newgm, subdir)`, for `session-console.cpp`: 1 when it loaded, and
/// 0 also where the frame then holds an exception or a continuation.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_safe_load(
    s: &crate::session::Services,
    frame: *mut crate::session::Frame,
    filename: ByteSpan,
    fop: SaveLoadOperation,
    dft: DetailedFileType,
    newgm: GameMode,
    subdir: Subdirectory,
) -> u8 {
    let input = LoadInput::File {
        // SAFETY: This function's contract.
        filename: unsafe { filename.bytes() }.to_vec(),
        fop,
        dft,
        subdir,
    };
    let loaded = crate::session::Session::new(s, frame).safe_load(input, newgm);
    u8::from(loaded == Ok(true))
}

/// `GetSaveLoadErrorMessage()`, its encoded bytes sunk into the target, for `session-console.cpp`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_save_load_error_message(
    sink: crate::news_func::Sink,
    target: *mut std::ffi::c_void,
) {
    let message = crate::saveload::control::get_save_load_error_message();
    let bytes = message.as_bytes();
    sink(target, bytes.as_ptr(), bytes.len());
}

/// What [`after_load_game`](crate::afterload::sequence::after_load_game) calls with 1 on entry
/// and with 0 on every return.
static AFTER_LOAD_OBSERVER: OnceLock<extern "C" fn(u8)> = OnceLock::new();

/// Have every later `AfterLoadGame` call `observer`, for `orders-console.cpp`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_observe_after_load(observer: extern "C" fn(u8)) {
    AFTER_LOAD_OBSERVER.get_or_init(|| observer);
}

/// Tell the observer, if any, that `AfterLoadGame` starts or returns.
pub(crate) fn observe_after_load(entering: bool) {
    if let Some(observer) = AFTER_LOAD_OBSERVER.get() {
        observer(entering.into());
    }
}

/// What [`observe_error_message`] calls with the level and the decoded summary and detail.
static ERROR_MESSAGE_OBSERVER: OnceLock<extern "C" fn(WarningLevel, ByteSpan, ByteSpan)> =
    OnceLock::new();

/// Have every later `ShowErrorMessage` of the core call `observer`, for
/// `error-messages-fixture.hpp`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub extern "C" fn openttd_test_observe_error_messages(
    observer: extern "C" fn(WarningLevel, ByteSpan, ByteSpan),
) {
    ERROR_MESSAGE_OBSERVER.get_or_init(|| observer);
}

/// Tell the observer, if any, of a message, before it is shown.
pub(crate) fn observe_error_message(
    wl: WarningLevel,
    summary_msg: &EncodedString,
    detailed_msg: &EncodedString,
) {
    if let Some(observer) = ERROR_MESSAGE_OBSERVER.get() {
        let decoded = |message: &EncodedString| {
            if message.is_empty() {
                return Vec::new();
            }
            message.get_decoded_string()
        };
        let (summary, detail) = (decoded(summary_msg), decoded(detailed_msg));
        observer(wl, ByteSpan::of(&summary), ByteSpan::of(&detail));
    }
}

/// What [`observe_game_packet`] calls with the client's ID and the bytes behind the MAC.
static GAME_PACKET_OBSERVER: OnceLock<extern "C" fn(u32, *const u8, usize)> = OnceLock::new();

/// Have every later packet of a game's socket passed to `observer`, for
/// `network_protocol-console.cpp`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub extern "C" fn openttd_test_observe_game_packets(
    observer: extern "C" fn(u32, *const u8, usize),
) {
    GAME_PACKET_OBSERVER.get_or_init(|| observer);
}

/// Tell the observer, if any, of a packet that a game's socket received and decrypted, before the
/// packet is handled.
#[expect(unsafe_code, reason = "the address of the bytes behind the MAC")]
pub(crate) fn observe_game_packet(client_id: impl FnOnce() -> u32, packet: &crate::packet::State) {
    if let Some(observer) = GAME_PACKET_OBSERVER.get() {
        // SAFETY: The position of a packet lies within its bytes.
        let data = unsafe { packet.data.add(usize::from(packet.position)) };
        observer(client_id(), data, packet.remaining());
    }
}

/// `_network_coordinator_client.connecting`, for `content_protocol-console.cpp`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub extern "C" fn openttd_test_coordinator_connecting() -> u8 {
    crate::network_coordinator::connecting().into()
}

/// What [`observe_callback`] calls: with the callback's index, the command, its result and the tile.
type CallbackObserver = extern "C" fn(u8, u8, *const crate::services::CommandCost, u32);
static CALLBACK_OBSERVER: OnceLock<CallbackObserver> = OnceLock::new();

/// Have every later callback of a command passed to `observer`, for `network_protocol-console.cpp`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub extern "C" fn openttd_test_observe_callbacks(observer: CallbackObserver) {
    CALLBACK_OBSERVER.get_or_init(|| observer);
}

/// Tell the observer, if any, of a callback before it runs.
pub(crate) fn observe_callback(callback: u8, reply: &crate::network_command::Reply<'_>) {
    if let Some(observer) = CALLBACK_OBSERVER.get() {
        let cmd = reply.cmd.to_underlying();
        observer(callback, cmd, reply.result.0, reply.tile.base());
    }
}

/// What [`background_loop_ended`] calls.
static BACKGROUND_LOOP_OBSERVER: OnceLock<extern "C" fn()> = OnceLock::new();

/// Have `observer` called at the end of every later `NetworkBackgroundLoop`, for
/// `network_protocol-console.cpp`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub extern "C" fn openttd_test_observe_background_loops(observer: extern "C" fn()) {
    BACKGROUND_LOOP_OBSERVER.get_or_init(|| observer);
}

/// Tell the observer, if any, that a `NetworkBackgroundLoop` has ended.
pub(crate) fn background_loop_ended() {
    if let Some(observer) = BACKGROUND_LOOP_OBSERVER.get() {
        observer();
    }
}

/// Have a client of the server, which is catching up, receive these bytes, for
/// `network_connection.cpp`. `fields` gets the result, the client's status, whether it has quit, and
/// the last frames of its token, itself and the server. The client is deleted.
///
/// # Safety
/// `bytes` views live bytes, and `frame` is live for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
pub unsafe extern "C" fn openttd_test_client_catches_up(
    session: &crate::session::Services,
    network: &crate::network_frame::Services,
    frame: *mut crate::session::Frame,
    bytes: ByteSpan,
    fields: &mut [u32; 6],
) {
    use crate::network_server::{self as server, ClientStatus};
    use crate::network_socket as socket;
    use crate::raw_field::{read_field, write_field};
    let cs = server::testing::client(574);
    server::set_status(cs, ClientStatus::STATUS_PRE_ACTIVE);
    let sync = socket::sync(cs);
    write_field!(sync, receive_limit, crate::network_config::COMPAT_MTU);
    write_field!(sync, last_frame, 123);
    write_field!(sync, last_frame_server, 456);
    // SAFETY: This function's contract.
    let received = crate::network_tcp::testing::received(unsafe { bytes.bytes() });
    crate::network_tcp::set_sock(socket::tcp(cs), received);

    let result = crate::network_dispatch::receive_packets(session, network, cs, frame);
    *fields = [
        result.map_or(0, |result| u32::from(result.to_underlying())),
        u32::from(socket::status(cs)),
        u32::from(crate::network_frame::socket_has_quit(cs)),
        read_field!(sync, last_token_frame),
        read_field!(sync, last_frame),
        read_field!(sync, last_frame_server),
    ];
    server::delete(cs);
}

/// Whether the whole screen was marked for repaint since the last call.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_take_whole_screen_dirty() -> u8 {
    crate::gfx_func::screen::take_whole_screen_dirty().into()
}

/// `MockGfxLoadSprites`: every sprite of the base set and its extra sprites, as an empty image.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_load_mock_sprites() {
    use crate::sprites::{OPENTTD_SPRITE_COUNT, SPR_OPENTTD_BASE};
    crate::spritecache::gfx_init_sprite_mem();
    for sprite in 0..=SPR_OPENTTD_BASE + u32::from(OPENTTD_SPRITE_COUNT) {
        let sprite_type = if crate::spritecache::is_mapgen_sprite_id(sprite) {
            SpriteType::MapGen
        } else {
            SpriteType::Normal
        };
        let data = [0; size_of::<crate::spritecache_type::Sprite>()];
        crate::spritecache::testing::set_sprite(sprite, sprite_type, 0, &data);
    }
}

/// Compare the in-place map reads with the typed services and with the native
/// header accessors that `observe` runs, before and after `mutate`.
/// # Safety
/// `statics` is the canonical descriptor after `Map::Allocate`, or a copy of it
/// with assertions off, so `TileTypeAccess::raw`'s contract holds: its base and
/// extended arrays are initialized for its count. `tile` is in range where
/// assertions are off. The allocation and dimensions stay live and unchanged
/// through both `observe` and `mutate` calls: `mutate` preserves them and
/// cannot reset, load or yield.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_map_read_probe(
    statics: *const MapStorage,
    shared: *const Services,
    tile: u32,
    mutate: extern "C" fn(u32),
    observe: extern "C" fn(u32, *mut MapLeafOracle),
) -> u8 {
    let s = unsafe { &*shared };
    let (allocation, dimensions) = unsafe { MapStorage::load(statics) };
    let world = World {
        types: unsafe { TileTypeAccess::raw(allocation) },
        shared: s,
        dimensions,
    };
    let map = &world.types;
    let x = world.dimensions.size_x();
    let y = world.size_y();
    let index = TileIndex::from_base(tile);
    let mut flat = MapLeafOracle::default();
    observe(tile, &raw mut flat);
    if crate::tile_map::is_tile_flat(map, index, x, y) != Some(flat.tile_flat != 0) {
        return u8::from(false);
    }
    match map.read(index) {
        TileType::MP_CLEAR => {
            let mut clear = MapLeafOracle::default();
            observe(tile, &raw mut clear);
            if is_snow_tile(map, index).map(u32::from) != Some(clear.clear_snow)
                || get_clear_density(map, index).map(u32::from) != Some(clear.clear_density)
                || get_clear_counter(map, index).map(u32::from) != Some(clear.clear_counter)
            {
                return u8::from(false);
            }
            if is_clear_ground(map, index, ClearGround::CLEAR_FIELDS) == Some(true) {
                if [
                    (clear.fence_ne, DiagDirection::DIAGDIR_NE),
                    (clear.fence_se, DiagDirection::DIAGDIR_SE),
                    (clear.fence_sw, DiagDirection::DIAGDIR_SW),
                    (clear.fence_nw, DiagDirection::DIAGDIR_NW),
                ]
                .into_iter()
                .any(|(expected, dir)| {
                    require_field(map, index).map(|fields| {
                        get_fence(&fields, dir, || crate::services_assert::not_reached())
                    }) != Some(expected)
                }) || require_field(map, index).map(|fields| get_field_type(&fields))
                    != Some(clear.field_type)
                    || require_field(map, index)
                        .map(|fields| u32::from(get_industry_index_of_field(&fields).base()))
                        != Some(clear.field_industry)
                {
                    return u8::from(false);
                }
            } else if allocation.assertions
                && require_field(map, index)
                    .map(|fields| get_field_type(&fields))
                    .is_some()
            {
                return u8::from(false);
            }
        }
        TileType::MP_TREES => {
            let mut tree = MapLeafOracle::default();
            observe(tile, &raw mut tree);
            if get_tree_ground(map, index).map(|g| u32::from(g.to_underlying()))
                != Some(tree.tree_ground)
                || get_tree_density(map, index).map(u32::from) != Some(tree.tree_density)
                || get_tree_type(map, index).map(|t| u32::from(t.to_underlying()))
                    != Some(tree.tree_type)
                || get_tree_count(map, index).map(u32::from) != Some(tree.tree_count)
                || get_tree_growth(map, index).map(|g| u32::from(g.to_underlying()))
                    != Some(tree.tree_growth)
            {
                return u8::from(false);
            }
        }
        _ => {}
    }
    let kind = map.read(index);
    u8::from(
        (!allocation.assertions
            || kind == TileType::MP_CLEAR
            || is_snow_tile(map, index).is_none())
            && (!allocation.assertions
                || kind == TileType::MP_TREES
                || get_tree_type(map, index).is_none())
            && (!allocation.assertions
                || kind == TileType::MP_WATER
                || crate::water_map::is_coast(map, index).is_none())
            && (allocation.assertions || is_snow_tile(map, index).is_some())
            && map_read_probe(&world, index, mutate, observe),
    )
}

/// `GenerateWorldSetAbortCallback`, for fixtures that replace the registered cleanup.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_world_set_abort_callback(callback: Option<GWAbortProc>) {
    crate::genworld::generate_world_set_abort_callback(callback);
}

/// Observe world-generation progress updates (`is_set`, `cls`, `total`) and optionally abort (1).
#[expect(unsafe_code, reason = "fixture C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_observe_generation_progress(
    observer: Option<crate::genworld::ProgressObserver>,
) {
    crate::genworld::set_progress_observer(observer);
}

/// `AbortGeneratingWorld`, for `generation-console.hpp` abort cancellation probes.
#[expect(unsafe_code, reason = "fixture C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_abort_generating_world() {
    crate::genworld::abort_generating_world();
}

/// `SetGeneratingWorldProgress`, for fixtures that restore the enclosing progress stage.
#[expect(unsafe_code, reason = "fixture C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_set_generating_world_progress(cls: u8, total: u32) {
    let _ = crate::genworld::set_generating_world_progress(
        crate::genworld::GenWorldProgress::from_underlying(cls),
        total,
    );
}

/// `LoadHeightmap`, which has no production caller beside `GenerateLandscape`.
/// # Safety
/// As `landscape_generation::load_heightmap`; `filename` views live bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_load_heightmap(
    a: *const GenerationServices,
    dft: u8,
    filename: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(unsafe {
        crate::landscape_generation::load_heightmap(
            a,
            crate::fileio_type::DetailedFileType::from_underlying(dft),
            filename.bytes(),
        )
    })
}

/// `HighestSnowLine`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_snow_line_highest() -> u8 {
    crate::snow_line::highest_snow_line()
}

/// `_station_kdtree.Insert(st->index)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_insert(s: *const Services, st: *mut BaseStation) {
    crate::station::spatial::insert(unsafe { &*s }, st);
}
/// `delete cp`, for the consoles' packets no list holds.
///
/// # Safety
/// `cp` is a live packet of the pool in no list, not read after.
#[expect(
    unsafe_code,
    reason = "the exported symbol, and deletes the console's live packet"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_cargo_packet_delete(
    cp: *mut crate::cargo_storage::CargoPacket,
) {
    // SAFETY: The caller's contract: a live packet of the pool, which no list holds.
    unsafe { crate::cargo_storage::CargoPacket::delete(cp) };
}

// Mixed widths force padding; the recursive pointer checks the generated native type.
crate::abi::shared_records! {
    fn abi_record;
    "OpenTTDAbiRecordFixture" ["record_test"] => pub struct AbiRecordFixture {
        pub tag: u8,
        pub value: crate::tile_type::TileIndex,
        pub count: usize,
        pub data: *mut u8,
        pub next: *const AbiRecordFixture,
    }
}

/// Nested `CommandCost` results on the stack stay distinct, and each is
/// destroyed on return.
/// # Safety
/// The supplied table constructs and destroys native objects in the advertised storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_command_stack_probe(
    s: &crate::services::CommandCostServices,
) -> u8 {
    u8::from(unsafe {
        /* SAFETY: synchronous costs never escape or outlive this call. */
        crate::command::with_cost(s, |outer| {
            crate::command::with_cost(s, |inner| {
                outer.zero();
                inner.zero();
                outer.0 != inner.0 && outer.succeeded() && inner.succeeded()
            })
        })
    })
}

/// Observe GRF text bytes and language state, which saves do not contain.
/// # Safety
/// The visitor is synchronous and may read, but cannot mutate, the text table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_text_dump(
    context: *const std::ffi::c_void,
    visitor: unsafe extern "C" fn(
        *const std::ffi::c_void,
        u32,
        u32,
        u8,
        u32,
        u32,
        crate::services::ByteSpan,
    ),
) -> u8 {
    unsafe { crate::newgrf_text::visit(context, visitor) }
}

/// Exercise production object generation through native fixture storage.
#[expect(unsafe_code, reason = "fixture C ABI export calling generate_objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_object_generate(
    s: *const crate::objects::ObjectServices,
    out: *mut crate::services::CommandCost,
    tmp: *mut crate::services::CommandCost,
    aux: *mut crate::services::CommandCost,
) -> u8 {
    // SAFETY: This module's contract: `s` and the three costs are live for the call.
    u8::from(unsafe { crate::objects::generate_objects(s, out, tmp, aux) }.is_ok())
}

/// Exercise production tree generation with native fixture callbacks. Returns 1 when aborted.
#[expect(unsafe_code, reason = "fixture C ABI export calling trees::generate")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_trees_generate(
    services: *const crate::trees::TreeServices,
    shared: *const Services,
) -> u8 {
    // SAFETY: This module's contract: `services` and `shared` are live for the call.
    u8::from(unsafe { crate::trees::generate(services, shared) }.is_err())
}

/// `RecursiveCommandCounter` construction for the console fixtures, which hold the counter
/// until `openttd_test_command_leave`; returns `IsTopLevel()`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_command_enter() -> u8 {
    std::mem::forget(crate::command::RecursiveCommandCounter::new());
    u8::from(crate::command::is_top_level())
}

/// `RecursiveCommandCounter` destruction for the console fixtures.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_command_leave() {
    crate::command::RecursiveCommandCounter::leave();
}

/// `_cleared_object_areas.clear()`, as a top-level command begins, for the objects console.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_clear_object_areas() {
    crate::objects::clear_areas();
}

/// `CommandTraits<cmd>::proc(flags, args...)` for the console fixtures, whose `CommandCost` is
/// `out`. No fixture starts an AI with it, so nothing raises.
/// # Safety
/// `cmd` is a valid command, `args` its packed arguments and `out` a `CommandCost()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_command_proc(
    cmd: crate::command_type::Commands,
    args: crate::services::ByteSpan,
    flags: u16,
    out: *mut crate::services::CommandCost,
    results: &mut crate::command::PackedResults,
) {
    // SAFETY: The caller's contract.
    let args = unsafe { args.bytes() };
    let out = crate::services::Cost(out, crate::command_post::command().cost);
    let flags = crate::command_type::DoCommandFlags::from_base(flags);
    crate::command_table::entry(cmd).unpack(args, |command| {
        let _ = command.run_proc(out, flags, std::ptr::null_mut());
        command.write_results(results);
    });
}

/// A deep copy of an engine's bindings, which no pool owns.
/// # Safety
/// The fixture owns the result, and `openttd_test_engine_bindings_drop` frees it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_bindings_clone(
    source: &crate::engine::bindings::Bindings,
) -> *mut crate::engine::bindings::Bindings {
    Box::into_raw(Box::new(source.clone()))
}
/// Frees a copy from `openttd_test_engine_bindings_clone`.
/// # Safety
/// `snapshot` is freed once, after every view of it has ended.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_bindings_drop(
    snapshot: *mut crate::engine::bindings::Bindings,
) {
    drop(unsafe { Box::from_raw(snapshot) });
}
/// Empties an engine's cargo sprite groups.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_engine_sprites_clear(
    destination: &mut crate::industrytype::NativeVec<crate::engine::bindings::CargoBinding>,
) {
    *destination = crate::industrytype::NativeVec::new();
}
/// Replaces a vector of plain elements of `size` bytes aligned to `align`, such as an engine's
/// badges, a fixture file's labels or a sprite group's groups, adjusts or ranges, with `count`
/// elements from `items`.
/// # Safety
/// `destination` is a `RustVector` of such elements, which have no destructor, and `items` is
/// readable for `count` of them and may alias `destination`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_vector_assign(
    destination: *mut crate::industrytype::NativeVec<u8>,
    items: *const u8,
    count: usize,
    size: usize,
    align: usize,
) {
    // SAFETY: The caller's contract; every `NativeVec` has the same header whatever its
    // element, and the element layout is the caller's.
    unsafe {
        crate::industrytype::NativeVec::assign_bytes(destination, items, count, size, align);
    }
}
/// `new T()` of the group kind `kind`: a group with the original's default members, in the
/// sprite-group pool. The caller sets a constructor's arguments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_new(
    kind: crate::newgrf_spritegroup::SpriteGroupKind,
) -> *mut crate::newgrf_spritegroup::SpriteGroup {
    use crate::newgrf_spritegroup::{
        CallbackResultSpriteGroup, DeterministicSpriteGroup, IndustryProductionSpriteGroup,
        RandomizedSpriteGroup, RealSpriteGroup, ResultSpriteGroup, SpriteGroupKind,
        TileLayoutSpriteGroup, allocate_group,
    };
    // SAFETY: Fixtures run serialized.
    unsafe {
        match kind {
            SpriteGroupKind::REAL => allocate_group(RealSpriteGroup::new).cast(),
            SpriteGroupKind::DETERMINISTIC => allocate_group(DeterministicSpriteGroup::new).cast(),
            SpriteGroupKind::RANDOMIZED => allocate_group(RandomizedSpriteGroup::new).cast(),
            SpriteGroupKind::CALLBACK => {
                allocate_group(|base| CallbackResultSpriteGroup { base, result: 0 }).cast()
            }
            SpriteGroupKind::RESULT => allocate_group(|base| ResultSpriteGroup {
                base,
                num_sprites: 0,
                sprite: 0,
            })
            .cast(),
            SpriteGroupKind::LAYOUT => allocate_group(TileLayoutSpriteGroup::new).cast(),
            SpriteGroupKind::PRODUCTION => {
                allocate_group(IndustryProductionSpriteGroup::new).cast()
            }
            _ => crate::services_assert::not_reached(),
        }
    }
}
/// `delete group` of a group of the sprite-group pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_delete(
    group: *mut crate::newgrf_spritegroup::SpriteGroup,
) {
    // SAFETY: The fixture's live pooled group, not read after.
    unsafe { crate::newgrf_spritegroup::destroy_group(group) };
}
/// The destructor of an unpooled group's members (a fixture's stack group): its vectors or its
/// layout, freed in place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_sprite_group_drop(
    group: *mut crate::newgrf_spritegroup::SpriteGroup,
) {
    // SAFETY: The fixture's live unpooled group, not read after.
    unsafe { crate::newgrf_spritegroup::drop_group_in_place(group) };
}
/// `SpriteGroup::CanAllocateItem(n)`, which grants the next `n` allocations' assertion credit.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_sprite_group_can_allocate(n: usize) -> u8 {
    u8::from(crate::newgrf_spritegroup::can_allocate_item(n))
}
/// The sprite-group pool's descriptor, for the fixtures' pool reads.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_sprite_group_pool() -> *const crate::pool::PoolDescriptor {
    crate::newgrf_spritegroup::pool_descriptor()
}
/// `e->grf_prop.SetSpriteGroup(cargo, group)` of the live engine record `engine`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_engine_sprite(
    engine: *const crate::engine::Lifecycle,
    cargo: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    crate::vehicle::EngineRef::of(engine)
        .grf_prop()
        .set_sprite_group(crate::cargo_type::CargoType::from_base(cargo), group);
}

/// `HouseSpec::Specs().resize(count)` for a fixture: new slots are `HouseSpec{}`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_house_specs_resize(count: usize) {
    // SAFETY: Fixtures run serialized; no view of the vector outlives the call.
    unsafe { crate::house::house_specs() }.resize(count, crate::house::HouseSpec::EMPTY);
}
/// `*target = *source` of two house specs for a fixture: a deep copy, badges included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_house_spec_copy(
    target: *mut crate::house::HouseSpec,
    source: *const crate::house::HouseSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// `*target = *source` of two airport specs for a fixture: a deep copy, layouts and badges
/// included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_spec_copy(
    target: *mut crate::newgrf_airport::AirportSpec,
    source: *const crate::newgrf_airport::AirportSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// The destruction of a fixture's own `AirportSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_spec_drop(
    spec: *mut crate::newgrf_airport::AirportSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `*target = *source` of two airport tile specs for a fixture: a deep copy, badges included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_tile_spec_copy(
    target: *mut crate::newgrf_airport::AirportTileSpec,
    source: *const crate::newgrf_airport::AirportTileSpec,
) {
    if std::ptr::eq(target, source) {
        return;
    }
    // SAFETY: Two distinct live specs.
    unsafe { (*target).clone_from(&*source) };
}
/// The destruction of a fixture's own `AirportTileSpec`, which frees its badges.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_airport_tile_spec_drop(
    spec: *mut crate::newgrf_airport::AirportTileSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// Frees a fixture's `GRFFile`: deletes its specs through `shared`, then frees its vectors.
/// The record's storage stays the caller's.
/// # Safety
/// `file` is a live record that started zeroed or as [`crate::newgrf::GRFFile::new`], and is
/// not used after the call but to release its storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_file_drop(
    shared: &Services,
    file: *mut crate::newgrf::GRFFile,
) {
    // SAFETY: The caller's contract.
    let handle = unsafe { crate::newgrf::GRFFileRef::of(shared, file) };
    handle.stations_clear();
    handle.housespec_clear();
    handle.objectspec_clear();
    handle.airportspec_clear();
    handle.airtspec_clear();
    handle.roadstops_clear();
    // SAFETY: The caller's contract; no handle outlives the clears above.
    unsafe { std::ptr::drop_in_place(file) };
}

/// A `GRFTextWrapper`'s shared list, or null without one: what the original's
/// `std::shared_ptr<GRFTextList>::get()` gives a fixture that lists every text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_grf_text_wrapper_list(
    text: *const crate::newgrf_text_type::GRFTextWrapper,
) -> *const crate::newgrf_text_type::GRFTextList {
    // SAFETY: The module's contract: the wrapper is live for the call.
    unsafe { &*text }.list().cast_const()
}

/// `t->GetOrCreateCargoSupplied(cargo)`, for the consoles and Catch2 tests.
#[expect(unsafe_code, reason = "the export and the fixture's live town")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_town_supplied_entry(
    t: *mut crate::town::Town,
    cargo: u8,
) -> *mut crate::town::SuppliedCargo {
    // SAFETY: The module's contract: the fixture's live town.
    unsafe { crate::town::supplied_entry(t, crate::cargo_type::CargoType::from_base(cargo)) }
}

/// `*spec = StationSpec()` for a fixture's own storage, which holds no spec yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_spec_default(
    spec: *mut crate::newgrf_station::StationSpec,
) {
    // SAFETY: The module's contract: the fixture's storage holds no live spec.
    unsafe { spec.write(crate::newgrf_station::StationSpec::DEFAULT) };
}
/// The destruction of a fixture's own `StationSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_spec_drop(
    spec: *mut crate::newgrf_station::StationSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `*spec = RoadStopSpec{}` for a fixture's own storage, which holds no spec yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_road_stop_spec_default(
    spec: *mut crate::newgrf_roadstop::RoadStopSpec,
) {
    // SAFETY: The module's contract: the fixture's storage holds no live spec.
    unsafe { spec.write(crate::newgrf_roadstop::RoadStopSpec::DEFAULT) };
}
/// The destruction of a fixture's own `RoadStopSpec`, which frees its vectors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_road_stop_spec_drop(
    spec: *mut crate::newgrf_roadstop::RoadStopSpec,
) {
    // SAFETY: The module's contract: the fixture's own live spec, dropped once.
    unsafe { std::ptr::drop_in_place(spec) };
}
/// `grf_prop.SetSpriteGroup(cargo, group)` of a station or road-stop spec's props.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_grf_props_sprite(
    props: *mut crate::engine::bindings::GrfProps,
    cargo: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    crate::engine::bindings::GrfPropsRef(props)
        .set_sprite_group(crate::cargo_type::CargoType::from_base(cargo), group);
}
/// `new Industry(tile)`, in the production pool's lowest free slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_new(tile: u32) -> *mut crate::industry::Industry {
    let pool = &crate::industry::INDUSTRY_POOL;
    let fits = pool.can_allocate(1);
    crate::services_assert::native_assert!(fits);
    pool.allocate(|index| crate::industry::Industry::new(index, TileIndex::from_base(tile)))
}
/// `Industry{}` with no index, for a fixture's own storage, which holds no industry yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_default(industry: *mut crate::industry::Industry) {
    let index = crate::industry_type::IndustryID::Invalid;
    // SAFETY: The module's contract: the fixture's storage holds no live industry.
    unsafe {
        industry.write(crate::industry::Industry::new(
            index,
            TileIndex::INVALID_TILE,
        ));
    };
}
/// The destruction of a fixture's own industry, outside the pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_industry_drop(industry: *mut crate::industry::Industry) {
    // SAFETY: The module's contract: the fixture's own live industry, dropped once.
    unsafe { std::ptr::drop_in_place(industry) };
}
/// `Industry::industries[type].insert(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_register(kind: u8, id: u16) {
    crate::industry::industry_registry_insert(
        crate::industry_type::IndustryType::from_base(kind),
        crate::industry_type::IndustryID::from_base(id),
    );
}
/// `Industry::industries[type].erase(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_industry_unregister(kind: u8, id: u16) {
    crate::industry::industry_registry_erase(
        crate::industry_type::IndustryType::from_base(kind),
        crate::industry_type::IndustryID::from_base(id),
    );
}
/// `new Subsidy(cargo_type, src, dst, remaining)`, in the production pool's lowest free slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_subsidy_new(
    cargo: u8,
    src: crate::source_type::Source,
    dst: crate::source_type::Source,
    remaining: u16,
) -> *mut crate::subsidy_base::Subsidy {
    let pool = &crate::subsidy_base::SUBSIDY_POOL;
    let fits = pool.can_allocate(1);
    crate::services_assert::native_assert!(fits);
    pool.allocate(|index| crate::subsidy_base::Subsidy {
        cargo_type: crate::cargo_type::CargoType::from_base(cargo),
        remaining,
        src,
        dst,
        ..crate::subsidy_base::Subsidy::new(index)
    })
}
/// `RunTileLoop` over a fixture's own tables.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_tile_loop(input: *const crate::landscape_generation::Loop) {
    // SAFETY: The module's contract: live tables, and the serialized cursor.
    unsafe { crate::tile_loop::run((*input).settings, (*input).services) };
}
/// `OnTick_Station` over a fixture's own tables.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_station_tick(
    services: *const crate::station_service::World,
    links: *const crate::station_service::Links,
    visits: *const crate::vehicle::visits::Services,
) {
    // SAFETY: The module's contract: live tables.
    unsafe { crate::station_service::on_tick_station(&*services, &*links, &*visits) };
}
/// Replace the function that prints every debug line, and return the one it replaces, through
/// which a fixture prints a line without passing its own function again.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_debug_print_exchange(
    print: crate::debug::DebugPrint,
) -> crate::debug::DebugPrint {
    crate::debug::exchange_debug_print(print)
}

/// `_sounds`, for `tools/simulation/sound-pool-fixture.hpp`.
#[unsafe(no_mangle)]
extern "C" fn openttd_test_sounds()
-> *mut crate::industrytype::NativeVec<crate::sound_type::SoundEntry> {
    crate::newgrf_sound::sounds()
}

/// Callbacks supplied by `tools/simulation/drawing-primitives-console.cpp` for its `"drawing"`
/// null video driver.
struct DrawingDriverCallbacks {
    make_dirty: extern "C" fn(i32, i32, i32, i32),
    use_system_cursor: extern "C" fn() -> u8,
    destroyed: extern "C" fn(),
}

static DRAWING_DRIVER_CALLBACKS: OnceLock<DrawingDriverCallbacks> = OnceLock::new();

/// Null-backed video driver forwarding `MakeDirty`, `UseSystemCursor`, and `destroy` to the
/// `drawing-primitives` console fixture.
struct DrawingVideoDriver;

static DRAWING_VIDEO_DRIVER: &dyn crate::video_driver::VideoDriver = &DrawingVideoDriver;

impl crate::video_driver::VideoDriver for DrawingVideoDriver {
    fn start(&self, parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        crate::null_v::driver().start(parm)
    }

    fn stop(&self) {
        crate::null_v::driver().stop();
    }

    fn destroy(&self) {
        if let Some(cb) = DRAWING_DRIVER_CALLBACKS.get() {
            (cb.destroyed)();
        }
    }

    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        if let Some(cb) = DRAWING_DRIVER_CALLBACKS.get() {
            (cb.make_dirty)(left, top, width, height);
        }
    }

    fn main_loop(&self, session: &crate::session::Session<'_>) -> crate::session::Outcome {
        crate::null_v::driver().main_loop(session)
    }

    fn change_resolution(&self, w: i32, h: i32) -> bool {
        crate::null_v::driver().change_resolution(w, h)
    }

    fn toggle_fullscreen(&self, fullscreen: bool) -> bool {
        crate::null_v::driver().toggle_fullscreen(fullscreen)
    }

    fn use_system_cursor(&self) -> bool {
        DRAWING_DRIVER_CALLBACKS
            .get()
            .is_some_and(|cb| (cb.use_system_cursor)() != 0)
    }

    fn has_gui(&self) -> bool {
        false
    }

    fn get_name(&self) -> &'static str {
        "drawing"
    }
}

/// Register the `"drawing"` video driver for `tools/simulation/drawing-primitives-console.cpp`.
#[expect(unsafe_code, reason = "an export the fixtures call by name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_test_register_drawing_driver(
    make_dirty: extern "C" fn(i32, i32, i32, i32),
    use_system_cursor: extern "C" fn() -> u8,
    destroyed: extern "C" fn(),
) {
    let _ = DRAWING_DRIVER_CALLBACKS.set(DrawingDriverCallbacks {
        make_dirty,
        use_system_cursor,
        destroyed,
    });
    let _ = crate::driver::register(crate::video_driver::factory(
        0,
        "drawing",
        "Null Video Driver that notes its calls",
        &DRAWING_VIDEO_DRIVER,
        false,
    ));
}
