/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared deterministic fixtures for the pure-Rust sprite-cache, font-cache and text-layout
//! oracle tests (#1777).
//!
//! Generates the exact same synthetic `TEST` base graphics set, container v1/v2 GRFs, BDF /
//! `strikes.ttf` / `layout.bdf` / `fonts.conf` inputs, and in-memory `.lng` packs as
//! `tools/oracle-recipes/{sprite_cache,fonts,text_layout}_capture.py`, and wires a live
//! `PoolCore`-backed loader table for `gfxinit::gfx_load_sprites()`.

use super::is_mapgen_sprite_id;
use crate::base_media_base::Set;
use crate::base_media_graphics::GraphicsSet;
use crate::engine::{self, Lifecycle};
use crate::engine_type::EngineID;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::language::{choose_language, languages, read_language_pack};
use crate::pool::{NativeOps, PoolConfig, PoolCore, PoolDescriptor};
use crate::sprites::{
    PALETTE_TO_DARK_BLUE, PALETTE_TO_WHITE, SPR_ASCII_SPACE, SPR_ASCII_SPACE_BIG,
    SPR_ASCII_SPACE_SMALL, SPR_IMG_QUERY,
};
use crate::test_kit::{TestDir, leak, leak_mut};
use crate::vehicle_type::VehicleType;
use crate::window::installed::install as install_windows;
use std::cell::Cell;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

/// FNV-1a 64-bit offset basis.
pub(crate) const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
/// FNV-1a 64-bit prime.
pub(crate) const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// Git-tracked `OpenTTD` font filenames.
pub(crate) const OWN_FONTS: [&str; 4] = [
    "OpenTTD-Sans.ttf",
    "OpenTTD-Small.ttf",
    "OpenTTD-Serif.ttf",
    "OpenTTD-Mono.ttf",
];

/// Update a 64-bit FNV-1a hash with `data`.
pub(crate) fn fnv_update(mut value: u64, data: &[u8]) -> u64 {
    for &byte in data {
        value = (value ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
    }
    value
}

/// Update a 64-bit FNV-1a hash with a length-prefixed UTF-8 line.
pub(crate) fn fnv_record(value: u64, line: &str) -> u64 {
    let raw = line.as_bytes();
    let len = u64::try_from(raw.len()).expect("line length fits u64");
    fnv_update(fnv_update(value, &len.to_le_bytes()), raw)
}

/// Format `<count> <hex_digest>` over `lines` using length-prefixed FNV-1a.
pub(crate) fn digest_lines<S: AsRef<str>>(lines: &[S]) -> String {
    let mut value = FNV_OFFSET;
    for line in lines {
        value = fnv_record(value, line.as_ref());
    }
    format!("{} {value:016x}", lines.len())
}

/// Repo root (`rust/openttd-kernels/../..`).
pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Minimal no-op video driver so `adjust_gui_zoom` and `gfx_load_sprites` run their live paths.
struct TestVideoDriver;

impl crate::video_driver::VideoDriver for TestVideoDriver {
    fn start(&self, _parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        Ok(())
    }
    fn stop(&self) {}
    fn make_dirty(&self, _left: i32, _top: i32, _width: i32, _height: i32) {}
    fn main_loop(&self, _session: &crate::session::Session<'_>) -> crate::session::Outcome {
        Ok(())
    }
    fn change_resolution(&self, _w: i32, _h: i32) -> bool {
        false
    }
    fn toggle_fullscreen(&self, _fullscreen: bool) -> bool {
        false
    }
    fn get_name(&self) -> &'static str {
        "test-null"
    }
}

/* --- Live PoolCore-backed engine pool and full NewGRF loader fixture --- */

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ENGINE_POOL: Cell<*mut PoolCore> = const { Cell::new(null_mut()) };
}

/// Minimal native shell for a test engine slot: holds only its index so `PoolCore` can manage it.
#[repr(C)]
struct TestEngineShell {
    index: usize,
}

#[expect(unsafe_code, reason = "test PoolCore allocator callback")]
unsafe extern "C" fn engine_allocate(_: *mut c_void, size: usize) -> *mut c_void {
    let layout = std::alloc::Layout::from_size_align(
        size.max(size_of::<TestEngineShell>()),
        align_of::<TestEngineShell>(),
    )
    .expect("valid shell layout");
    // SAFETY: Non-zero layout allocated for this test pool and freed in `engine_deallocate`.
    unsafe { std::alloc::alloc_zeroed(layout).cast() }
}

#[expect(unsafe_code, reason = "test PoolCore deallocator callback")]
unsafe extern "C" fn engine_deallocate(_: *mut c_void, ptr: *mut c_void, size: usize) {
    let layout = std::alloc::Layout::from_size_align(
        size.max(size_of::<TestEngineShell>()),
        align_of::<TestEngineShell>(),
    )
    .expect("valid shell layout");
    // SAFETY: `ptr` was allocated by `engine_allocate` with the matching size.
    unsafe { std::alloc::dealloc(ptr.cast(), layout) };
}

#[expect(unsafe_code, reason = "test PoolCore set_index callback")]
unsafe extern "C" fn engine_set_index(_: *mut c_void, shell: *mut c_void, index: usize) {
    // SAFETY: `shell` was allocated by `engine_allocate` for `TestEngineShell`.
    unsafe { (*shell.cast::<TestEngineShell>()).index = index };
}

#[expect(unsafe_code, reason = "test PoolCore destroy callback")]
unsafe extern "C" fn engine_destroy(_: *mut c_void, shell: *mut c_void) {
    let pool = ENGINE_POOL.get();
    // SAFETY: `shell` is a live slot in `pool`, whose record is owned by `Box::into_raw`.
    unsafe {
        let index = (*shell.cast::<TestEngineShell>()).index;
        let desc = PoolCore::descriptor(pool);
        let record = (*desc).slots.as_slice()[index].record.cast::<Lifecycle>();
        PoolCore::retire_record(pool, index);
        if !record.is_null() {
            drop(Box::from_raw(record));
        }
        PoolCore::free_item(pool, size_of::<TestEngineShell>(), index);
    }
}

#[expect(unsafe_code, reason = "test engine construct_at callback")]
extern "C" fn engine_construct_at(r#type: u8, local_id: u16, index: u16) {
    let pool = ENGINE_POOL.get();
    // SAFETY: `pool` is the process's live test `PoolCore`; `index` is unique in this load.
    unsafe {
        let shell = PoolCore::allocate_at(pool, size_of::<TestEngineShell>(), usize::from(index))
            .expect("test engine slot");
        let record = Box::into_raw(Box::new(Lifecycle::default()));
        (*record).shell = shell.cast();
        (*record).index = EngineID::from_base(index);
        PoolCore::bind_record(pool, usize::from(index), record.cast());
        Lifecycle::construct(record, VehicleType::from_underlying(r#type), local_id);
    }
}

#[expect(unsafe_code, reason = "test engine construct callback")]
extern "C" fn engine_construct(r#type: u8, local_id: u16) -> *const Lifecycle {
    let pool = ENGINE_POOL.get();
    // SAFETY: `pool` is the process's live test `PoolCore`.
    unsafe {
        assert!(PoolCore::can_allocate(pool, 1));
        let shell =
            PoolCore::allocate(pool, size_of::<TestEngineShell>()).expect("test engine allocation");
        let index = (*shell.cast::<TestEngineShell>()).index;
        let record = Box::into_raw(Box::new(Lifecycle::default()));
        (*record).shell = shell.cast();
        (*record).index = EngineID::from_base(u16::try_from(index).expect("engine id fits u16"));
        PoolCore::bind_record(pool, index, record.cast());
        Lifecycle::construct(record, VehicleType::from_underlying(r#type), local_id);
        record
    }
}

/// Owned test engine pool; cleans and reclaims the `PoolCore` on drop.
pub(crate) struct FullLoaderGuard {
    pool: *mut PoolCore,
}

impl Drop for FullLoaderGuard {
    #[expect(unsafe_code, reason = "cleans and reclaims the test PoolCore on drop")]
    fn drop(&mut self) {
        // SAFETY: `self.pool` was allocated with `Box::into_raw` in `install_full_loader`.
        unsafe {
            PoolCore::clean(self.pool);
            ENGINE_POOL.set(null_mut());
            drop(Box::from_raw(self.pool));
        }
    }
}

extern "C" fn test_revision() -> *const crate::rev::RevisionVariables {
    const REV: crate::rev::RevisionVariables = crate::rev::RevisionVariables {
        build_date: crate::services::ByteSpan::of(b"test"),
        content_version: crate::services::ByteSpan::of(b"15.3"),
        newgrf_version: (15 + 16) << 24 | 3 << 20 | 1 << 19 | 0x6D64,
        revision: crate::services::ByteSpan::of(b"15.3"),
        revision_hash: crate::services::ByteSpan::of(b"0"),
        revision_modified: 0,
        revision_year: crate::services::ByteSpan::of(b"2026"),
        revision_tagged: 1,
    };
    &REV
}

extern "C" fn test_sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    &crate::newgrf_spritegroup::TEST_TABLE
}

fn build_test_engine_pool() -> *mut PoolCore {
    let pool_ptr = Box::into_raw(PoolCore::new(
        PoolConfig {
            max_size: usize::from(EngineID::End.base()),
            growth_step: 64,
            cache: false,
            item_size: size_of::<TestEngineShell>(),
            assertions: true,
        },
        NativeOps {
            context: null_mut(),
            allocate: engine_allocate,
            deallocate: engine_deallocate,
            set_index: engine_set_index,
            destroy: engine_destroy,
            post_destructor: crate::test_tables::noop2,
        },
    ));
    ENGINE_POOL.set(pool_ptr);
    pool_ptr
}

#[expect(unsafe_code, reason = "publishes leaked process-lifetime shared table")]
fn publish_test_shared_services() -> &'static crate::services::Services {
    let map_storage = leak_mut(crate::map::MapStorage {
        base: null_mut(),
        extended: null_mut(),
        log_x: 0,
        log_y: 0,
        size_x: 0,
        size_y: 0,
        size: 0,
        tile_mask: 0,
        initial_land_count: 0,
        assertions: true,
    });
    let shared: &'static crate::services::Services = leak(crate::services::Services {
        map: map_storage,
        revision: test_revision,
        snow_line_support: crate::snow_line::Support {
            create: crate::test_tables::unreachable0,
            destroy: crate::test_tables::noop1,
        },
        sprite_groups: test_sprite_groups,
        ..crate::test_tables::SHARED
    });
    // SAFETY: `shared` and `shared.map` live for the isolated test process.
    unsafe { crate::services_assert::publish_shared(shared) };
    shared
}

/// Install a live `PoolCore`, full `newgrf_loading::Services`, test video driver, window stubs,
/// and shared table so `gfxinit::gfx_load_sprites()` executes end-to-end.
#[expect(
    unsafe_code,
    reason = "wires process-lifetime test service tables and PoolCore"
)]
pub(crate) fn install_full_loader() -> FullLoaderGuard {
    static DRIVER: TestVideoDriver = TestVideoDriver;
    static ENGINE_LOADING_SLOT: crate::game_state::ServiceSlot<crate::engine_loading::Services> =
        crate::game_state::ServiceSlot::null();
    extern "C" fn loading_table() -> *const crate::engine_loading::Services {
        // SAFETY: Leaked below before any lookup.
        unsafe { ENGINE_LOADING_SLOT.table() }
    }

    crate::driver::testing::set_video_driver(&DRIVER);
    install_windows(&crate::news_func::testing::WINDOWS);

    let pool_ptr = build_test_engine_pool();
    let pool_slot: &'static *mut PoolCore = leak(pool_ptr);
    // SAFETY: `pool_ptr` is live until `FullLoaderGuard` drops.
    let desc_slot: &'static *const PoolDescriptor =
        leak(unsafe { PoolCore::descriptor(pool_ptr) }.cast_const());
    let shared = publish_test_shared_services();

    let caps: &'static crate::engine_capabilities::Services =
        leak(crate::engine_capabilities::Services {
            vehicles: &crate::test_tables::VEHICLE,
            loading: loading_table,
            pool: desc_slot,
            shared,
        });
    let identity: &'static crate::company_identity::Services =
        leak(crate::company_identity::Services {
            capabilities: caps,
            shared,
            ..crate::test_tables::COMPANY_IDENTITY
        });
    let engine_loading: &'static crate::engine_loading::Services =
        leak(crate::engine_loading::Services {
            capabilities: caps,
            construct: engine_construct,
            construct_at: engine_construct_at,
            identity,
            pool: pool_slot,
            resolver: &crate::newgrf_vehicle::TEST_TABLE,
            shared,
            ..crate::engine_loading::Services::TEST_TABLE
        });
    ENGINE_LOADING_SLOT.exchange(engine_loading);

    let engines: &'static engine::Services = leak(engine::Services {
        capabilities: caps,
        company: &crate::test_tables::COMPANY,
        shared,
        types: &crate::test_tables::TYPE_AVAILABILITY,
    });
    let generic: &'static crate::newgrf_generic::Services =
        leak(crate::newgrf_generic::Services::with_shared(shared));
    let houses: &'static crate::town::resolver::ResolverServices =
        leak(crate::town::resolver::ResolverServices {
            shared,
            towns: &crate::test_tables::TOWN_LEAVES,
        });
    let obj_resolver: &'static crate::objects::ResolverServices =
        leak(crate::objects::ResolverServices {
            existing_town: crate::test_tables::unreachable1,
            make_town: crate::test_tables::unreachable3,
        });
    let objects: &'static crate::objects::ObjectServices = leak(crate::objects::ObjectServices {
        command: &crate::test_tables::COMMANDS,
        company: &crate::test_tables::COMPANY,
        cost: &crate::test_tables::COMMAND_COSTS,
        resolver: obj_resolver,
        shared,
        towns: &crate::test_tables::TOWN_LEAVES,
    });

    crate::gfxinit::testing::install(&crate::gfxinit::testing::table(), shared, |table| {
        table.engine = engine_loading;
        table.engines = engines;
        table.generic = generic;
        table.houses = houses;
        table.objects = objects;
    });
    crate::newgrf_loading::reset_persistent_new_grf_data();
    // Match OpenTTD 15.3's default settings (`game_settings.ini`, `world_settings.ini`, `gui_settings.ini`).
    crate::settings_type::settings_game()
        .construction
        .train_signal_side
        .set(1);
    crate::settings_type::settings_game()
        .vehicle
        .road_side
        .set(1);
    crate::settings_type::settings_client()
        .gui
        .zoom_max
        .set(crate::zoom_type::ZoomLevel::Max);
    FullLoaderGuard { pool: pool_ptr }
}

/* --- Synthetic TEST base graphics set (matches sprite_cache_capture.py byte-for-byte) --- */

fn v1_literal_sprite(width: u16, height: u8, x_offs: i16, y_offs: i16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 127 + 16);
    let total = u16::try_from(data.len() + 8).expect("v1 sprite fits u16");
    out.extend_from_slice(&total.to_le_bytes());
    out.push(1);
    out.push(height);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&x_offs.to_le_bytes());
    out.extend_from_slice(&y_offs.to_le_bytes());
    for chunk in data.chunks(127) {
        out.push(u8::try_from(chunk.len()).expect("chunk <= 127"));
        out.extend_from_slice(chunk);
    }
    out
}

fn v1_recolour(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 3);
    out.extend_from_slice(
        &u16::try_from(data.len())
            .expect("recolour len fits u16")
            .to_le_bytes(),
    );
    out.push(0xFF);
    out.extend_from_slice(data);
    out
}

fn glyph_sprite(index: u32, spec: [u32; 7]) -> Vec<u8> {
    let [w_base, w_mod, h_base, h_mod, y_mod, mul_p, mul_i] = spec;
    let width = u16::try_from(w_base + index % w_mod).expect("width");
    let height = u8::try_from(h_base + index % h_mod).expect("height");
    let x_offs = i16::try_from(index % 3).expect("x_offs") - 1;
    let y_offs = -i16::try_from(index % y_mod).expect("y_offs");
    let offset = if mul_p == 19 {
        13
    } else if mul_p == 23 {
        17
    } else {
        19
    };
    let count = usize::from(width) * usize::from(height);
    let mut px = Vec::with_capacity(count);
    for p in 0..count {
        let p32 = u32::try_from(p).expect("pixel index");
        let b = if (p32 + index).is_multiple_of(5) {
            0
        } else {
            u8::try_from((p32 * mul_p + index * mul_i + offset) % 254 + 1).expect("px")
        };
        px.push(b);
    }
    v1_literal_sprite(width, height, x_offs, y_offs, &px)
}

const ASCII_GLYPH_COUNT: u32 = SPR_ASCII_SPACE_SMALL - SPR_ASCII_SPACE;
const SPR_ASCII_BIG_END: u32 = SPR_ASCII_SPACE_BIG + ASCII_GLYPH_COUNT;

fn base_sprite(sid: u32) -> Vec<u8> {
    match sid {
        SPR_ASCII_SPACE..SPR_ASCII_SPACE_SMALL => {
            glyph_sprite(sid - SPR_ASCII_SPACE, [3, 7, 6, 5, 3, 19, 7])
        }
        SPR_ASCII_SPACE_SMALL..SPR_ASCII_SPACE_BIG => {
            glyph_sprite(sid - SPR_ASCII_SPACE_SMALL, [2, 5, 4, 4, 2, 23, 11])
        }
        SPR_ASCII_SPACE_BIG..SPR_ASCII_BIG_END => {
            glyph_sprite(sid - SPR_ASCII_SPACE_BIG, [4, 9, 9, 6, 4, 29, 13])
        }
        SPR_IMG_QUERY => {
            let px: Vec<u8> = (0_u32..64)
                .map(|p| {
                    if p.is_multiple_of(7) {
                        0
                    } else {
                        u8::try_from((p * 31 + 7) % 254 + 1).expect("px")
                    }
                })
                .collect();
            v1_literal_sprite(8, 8, -4, -4, &px)
        }
        PALETTE_TO_DARK_BLUE..=PALETTE_TO_WHITE => {
            let c = sid - PALETTE_TO_DARK_BLUE;
            let mut data = Vec::with_capacity(257);
            data.push(0);
            for j in 0_u32..256 {
                data.push(((j * 13 + c * 17 + 5) & 0xFF) as u8);
            }
            v1_recolour(&data)
        }
        1000..1120 => {
            let px: Vec<u8> = (0_u32..(24 * 24))
                .map(|p| {
                    if (p + sid).is_multiple_of(9) {
                        0
                    } else {
                        u8::try_from((p * 37 + sid * 11 + 3) % 254 + 1).expect("px")
                    }
                })
                .collect();
            v1_literal_sprite(24, 24, -12, -12, &px)
        }
        _ => v1_literal_sprite(1, 1, 0, 0, &[((sid * 7 + 1) & 0xFF) as u8]),
    }
}

fn build_base_grf() -> Vec<u8> {
    let mut out = Vec::with_capacity(160_000);
    for sid in 0..4793 {
        out.extend_from_slice(&base_sprite(sid));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn build_logos_grf() -> Vec<u8> {
    let mut out = Vec::with_capacity(2_048);
    for k in 0_u32..103 {
        let sid = 4793 + k;
        if is_mapgen_sprite_id(sid) {
            let px: Vec<u8> = (0_u32..16)
                .map(|p| ((p * 17 + k * 5 + 1) & 0xFF) as u8)
                .collect();
            out.extend_from_slice(&v1_literal_sprite(4, 4, 0, 0, &px));
        } else {
            out.extend_from_slice(&v1_literal_sprite(
                1,
                1,
                0,
                0,
                &[((k * 13 + 3) & 0xFF) as u8],
            ));
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn md5_hex(bytes: &[u8]) -> String {
    let mut pos = 0;
    let hash = openttd_crypto::calculate_md5(bytes.len(), |buf| {
        let take = (bytes.len() - pos).min(buf.len());
        buf[..take].copy_from_slice(&bytes[pos..pos + take]);
        pos += take;
        take
    });
    let mut hex = String::with_capacity(32);
    for b in hash {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// Write the synthetic `TEST` base set + git-tracked fonts/extras into `dir/baseset/` and select it.
pub(crate) fn install_test_baseset(dir: &TestDir) -> TestSearchPaths {
    let media = repo_root().join("media/baseset");
    let base_bytes = build_base_grf();
    let logos_bytes = build_logos_grf();
    dir.write("baseset/base.grf", &base_bytes);
    dir.write("baseset/logos.grf", &logos_bytes);
    for name in ["orig_extra.grf", "openttd.grf"]
        .into_iter()
        .chain(OWN_FONTS)
    {
        let content = std::fs::read(media.join(name)).expect("git-tracked baseset asset");
        dir.write(&format!("baseset/{name}"), &content);
    }
    let extra_md5 = std::fs::read_to_string(media.join("orig_extra.grf.hash"))
        .expect("orig_extra.grf.hash")
        .trim()
        .to_owned();
    let obg = format!(
        "[metadata]\n\
         name = TEST\n\
         shortname = TEST\n\
         version = 1\n\
         description = Synthetic test graphics set\n\
         palette = DOS\n\n\
         [files]\n\
         base = base.grf\n\
         logos = logos.grf\n\
         arctic = logos.grf\n\
         tropical = logos.grf\n\
         toyland = logos.grf\n\
         extra = orig_extra.grf\n\n\
         [md5s]\n\
         base.grf = {}\n\
         logos.grf = {}\n\
         orig_extra.grf = {extra_md5}\n\n\
         [origin]\n\
         default = Synthetic test fixture\n",
        md5_hex(&base_bytes),
        md5_hex(&logos_bytes),
    );
    dir.write("baseset/test.obg", obg.as_bytes());

    let paths = TestSearchPaths::new(&[dir]);
    let media_sets = GraphicsSet::media();
    assert_eq!(media_sets.find_sets(), 1, "TEST baseset found");
    assert!(media_sets.set_set_by_name(b"TEST"), "select TEST baseset");
    paths
}

/* --- In-memory .lng compilation via openttd-strgen --- */

/// Compile the requested `src/lang/<stem>.txt` packs into `dir/lang/<stem>.lng` and populate `_languages`.
pub(crate) fn install_languages(dir: &TestDir, stems: &[&str]) {
    let lang_src = repo_root().join("src/lang");
    let master = std::fs::read(lang_src.join("english.txt")).expect("english.txt");
    for &stem in stems {
        let filename = format!("{stem}.txt");
        let text = if stem == "english" {
            master.clone()
        } else {
            std::fs::read(lang_src.join(&filename)).expect("translation txt")
        };
        let compiled = openttd_strgen::strgen::compile_language(
            &master,
            &text,
            filename.as_bytes(),
            stem != "english",
        )
        .expect("strgen compile_language");
        dir.write(&format!("lang/{stem}.lng"), &compiled);
    }
    let chosen = choose_language(b"english.lng", Some(b"en_GB")).expect("english language");
    assert!(read_language_pack(chosen), "read english.lng");
}

/// Switch the loaded language pack to `isocode` without checking missing glyphs.
pub(crate) fn read_language_by_isocode(isocode: &[u8]) {
    for lang in languages() {
        if crate::language::isocode(&lang.header).to_bytes() == isocode {
            assert!(read_language_pack(lang), "read language pack");
            return;
        }
    }
    panic!("language not found: {}", String::from_utf8_lossy(isocode));
}

/* --- Sprite-cache test GRFs (matches sprite_cache_capture.py byte-for-byte) --- */

const RGB: u8 = 1;
const ALPHA: u8 = 2;
const PALETTE: u8 = 4;
const STORED_SIZE: u8 = 0x02;
const ROWS: u8 = 0x08;
const NORMAL: u8 = 0;
const IN_4X: u8 = 1;
const IN_2X: u8 = 2;
const OUT_2X: u8 = 3;
const OUT_8X: u8 = 5;

fn grf_pixels(count: usize, seed: usize) -> Vec<u8> {
    (0..count)
        .map(|i| {
            if i.is_multiple_of(13) {
                0
            } else {
                u8::try_from(((i % 7) * 37 + (i / 11) * (seed + 1) + seed) & 0xFF)
                    .expect("masked byte")
            }
        })
        .collect()
}

fn grf_compress(data: &[u8]) -> Vec<u8> {
    use std::collections::HashMap;
    let mut out = Vec::new();
    let mut plain = Vec::new();
    let mut last: HashMap<[u8; 3], usize> = HashMap::new();
    let flush = |out: &mut Vec<u8>, plain: &mut Vec<u8>| {
        while !plain.is_empty() {
            let n = plain.len().min(128);
            out.push(u8::try_from(n & 0x7F).expect("literal run <= 128"));
            out.extend_from_slice(&plain[..n]);
            plain.drain(..n);
        }
    };
    let mut at = 0;
    while at < data.len() {
        let source = if at + 3 <= data.len() {
            last.get(&[data[at], data[at + 1], data[at + 2]]).copied()
        } else {
            None
        };
        let mut size = 0;
        if let Some(src) = source
            && at - src < 0x800
        {
            while size < 16 && at + size < data.len() && data[src + size] == data[at + size] {
                size += 1;
            }
        }
        let step = if size >= 3 { size } else { 1 };
        if size >= 3 {
            flush(&mut out, &mut plain);
            let offset = at - source.expect("matched");
            let neg_size = u8::try_from(0_usize.wrapping_sub(size) & 0x1F).expect("5-bit size");
            out.push((neg_size << 3) | u8::try_from(offset >> 8).expect("offset < 0x800"));
            out.push(u8::try_from(offset & 0xFF).expect("low byte"));
        } else {
            plain.push(data[at]);
        }
        for idx in at..(at + step) {
            if idx + 3 <= data.len() {
                last.insert([data[idx], data[idx + 1], data[idx + 2]], idx);
            }
        }
        at += step;
    }
    flush(&mut out, &mut plain);
    out
}

fn grf_rows(width: usize, height: usize, bpp: usize, seed: usize, container: u8) -> Vec<u8> {
    let is_wide = container == 2 && width > 256;
    let longest = if is_wide { 0x7FFF } else { 0x7F };
    let mut encoded = Vec::with_capacity(height);
    for y in 0..height {
        let mut row = Vec::new();
        let mut x = y % 5;
        loop {
            let length = longest
                .min(width.saturating_sub(x))
                .min(3 + (y * 7 + x) % 150);
            let is_last = x + length + 4 >= width;
            let flag = if is_last { longest + 1 } else { 0 };
            if is_wide {
                row.extend_from_slice(&u16::try_from(length | flag).expect("u16").to_le_bytes());
                row.extend_from_slice(&u16::try_from(x).expect("u16").to_le_bytes());
            } else {
                row.push(u8::try_from(length | flag).expect("u8"));
                row.push(u8::try_from(x).expect("u8"));
            }
            row.extend_from_slice(&grf_pixels(length * bpp, seed + y));
            if is_last {
                break;
            }
            x += length + 2;
        }
        encoded.push(row);
    }
    let mut table = Vec::new();
    for size in [2_usize, 4] {
        table.clear();
        let mut at = size * height;
        for row in &encoded {
            if size == 2 {
                let val = if at < (1 << 16) {
                    u16::try_from(at).expect("u16")
                } else {
                    0
                };
                table.extend_from_slice(&val.to_le_bytes());
            } else {
                table.extend_from_slice(&u32::try_from(at).expect("u32").to_le_bytes());
            }
            at += row.len();
        }
        if size == 4 || container == 1 || at <= 0xFFFF {
            break;
        }
    }
    for row in encoded {
        table.extend_from_slice(&row);
    }
    table
}

enum GrfEntry {
    Action(Vec<u8>),
    Raw(Vec<u8>),
}

fn old_sprite(
    width: u16,
    height: u8,
    offsets: (i16, i16),
    kind: u8,
    custom_data: Option<Vec<u8>>,
) -> GrfEntry {
    let (data, stream) = match custom_data {
        None => {
            let d = if kind & ROWS != 0 {
                grf_rows(
                    usize::from(width),
                    usize::from(height),
                    1,
                    usize::from(width),
                    1,
                )
            } else {
                grf_pixels(usize::from(width) * usize::from(height), usize::from(width))
            };
            let s = grf_compress(&d);
            (d, s)
        }
        Some(d) => {
            let s = if kind & STORED_SIZE != 0 {
                d.clone()
            } else {
                grf_compress(&d)
            };
            (d, s)
        }
    };
    let size = if kind & STORED_SIZE != 0 {
        stream.len()
    } else {
        data.len()
    };
    let mut out = Vec::with_capacity(stream.len() + 10);
    out.extend_from_slice(&u16::try_from(size + 8).expect("u16").to_le_bytes());
    out.push(kind);
    out.push(height);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&offsets.0.to_le_bytes());
    out.extend_from_slice(&offsets.1.to_le_bytes());
    out.extend_from_slice(&stream);
    GrfEntry::Raw(out)
}

struct ImageSpec {
    zoom: u8,
    colours: u8,
    width: u16,
    height: u16,
    offsets: (i16, i16),
    kind: u8,
    data: Option<Vec<u8>>,
    size: Option<u32>,
    more: u32,
}

impl ImageSpec {
    fn plain(zoom: u8, colours: u8, width: u16, height: u16) -> Self {
        Self {
            zoom,
            colours,
            width,
            height,
            offsets: (0, 0),
            kind: 0,
            data: None,
            size: None,
            more: 0,
        }
    }

    fn record(&self) -> Vec<u8> {
        let bpp =
            usize::from(3 * (self.colours & RGB) + ((self.colours >> 1) & 1) + (self.colours >> 2));
        let data = match &self.data {
            Some(d) => d.clone(),
            None if self.kind & ROWS != 0 => grf_rows(
                usize::from(self.width),
                usize::from(self.height),
                bpp,
                usize::from(self.zoom),
                2,
            ),
            None => grf_pixels(
                usize::from(self.width) * usize::from(self.height) * bpp,
                usize::from(self.zoom) + usize::from(self.colours),
            ),
        };
        let mut body = Vec::new();
        body.push(self.colours | self.kind);
        body.push(self.zoom);
        body.extend_from_slice(&self.height.to_le_bytes());
        body.extend_from_slice(&self.width.to_le_bytes());
        body.extend_from_slice(&self.offsets.0.to_le_bytes());
        body.extend_from_slice(&self.offsets.1.to_le_bytes());
        if self.kind & ROWS != 0 {
            let sz = self
                .size
                .unwrap_or_else(|| u32::try_from(data.len()).expect("u32"));
            body.extend_from_slice(&sz.to_le_bytes());
        }
        body.extend_from_slice(&grf_compress(&data));
        let mut rec = Vec::with_capacity(body.len() + 4);
        let len = u32::try_from(body.len()).expect("u32") + self.more;
        rec.extend_from_slice(&len.to_le_bytes());
        rec.extend_from_slice(&body);
        rec
    }
}

fn recolour_entries() -> Vec<GrfEntry> {
    let mut base = Vec::with_capacity(257);
    base.push(0);
    for i in 0_u32..256 {
        base.push(((i * 5 + 3) & 0xFF) as u8);
    }
    let mut more = base.clone();
    more.extend_from_slice(b"more");
    vec![
        GrfEntry::Action(base[..17].to_vec()),
        GrfEntry::Action(base),
        GrfEntry::Action(more),
    ]
}

fn build_old_entries() -> Vec<GrfEntry> {
    let mut entries = vec![
        old_sprite(1, 1, (0, 0), 1, None),
        old_sprite(13, 7, (-6, -3), 1, None),
        old_sprite(70, 90, (-31, 5), 1, None),
        old_sprite(64, 31, (-31, 0), ROWS | 1, None),
        old_sprite(200, 20, (-100, -10), ROWS | 1, None),
        old_sprite(300, 9, (0, 0), ROWS | 1, Some(grf_rows(250, 9, 1, 3, 1))),
        old_sprite(33, 12, (0, 0), STORED_SIZE | 1, None),
        old_sprite(9, 9, (0, 0), 1, Some(grf_pixels(100, 9))),
        old_sprite(
            4,
            4,
            (0, 0),
            STORED_SIZE | 1,
            Some([&[0x20_u8][..], &grf_pixels(32, 1)].concat()),
        ),
        old_sprite(
            4,
            4,
            (0, 0),
            STORED_SIZE | 1,
            Some([&[0x0A_u8][..], &grf_pixels(10, 1), &[0x80, 0x05]].concat()),
        ),
        old_sprite(
            4,
            4,
            (0, 0),
            STORED_SIZE | 1,
            Some([&[0x04_u8][..], &grf_pixels(4, 1), &[0xF0, 0x09]].concat()),
        ),
        old_sprite(
            4,
            2,
            (0, 0),
            ROWS | 1,
            Some(
                [
                    &4_u16.to_le_bytes()[..],
                    &60000_u16.to_le_bytes(),
                    b"\x80\x00\x80\x00",
                ]
                .concat(),
            ),
        ),
        old_sprite(
            4,
            2,
            (0, 0),
            ROWS | 1,
            Some(
                [
                    &4_u16.to_le_bytes()[..],
                    &6_u16.to_le_bytes(),
                    b"\x80\x00\x85\x00abcdefgh",
                ]
                .concat(),
            ),
        ),
        old_sprite(9, 9, (0, 0), 1, Some(grf_pixels(60, 9))),
        old_sprite(40000, 1, (0, 0), STORED_SIZE | 1, Some(b"\x01a".to_vec())),
        GrfEntry::Raw([&1_u16.to_le_bytes()[..], b"\xff\x00"].concat()),
    ];
    entries.extend(recolour_entries());
    entries.push(old_sprite(5, 5, (2, 2), 1, None));
    entries
}

fn build_v2_zoom_and_palette_records(all: u8) -> Vec<Vec<Vec<u8>>> {
    let mut sprites: Vec<Vec<Vec<u8>>> = Vec::new();
    for colours in 1..8 {
        for kind in [0, ROWS] {
            sprites.push(vec![
                ImageSpec {
                    offsets: (-10, -4),
                    kind,
                    ..ImageSpec::plain(NORMAL, colours, 21, 10)
                }
                .record(),
            ]);
        }
    }
    for zoom in 0..6 {
        for colours in [PALETTE, all] {
            sprites.push(vec![
                ImageSpec {
                    offsets: (-17, 3),
                    ..ImageSpec::plain(zoom, colours, 37, 18)
                }
                .record(),
            ]);
        }
    }
    sprites.push(vec![
        ImageSpec {
            offsets: (-9, -5),
            ..ImageSpec::plain(NORMAL, PALETTE, 20, 10)
        }
        .record(),
        ImageSpec {
            offsets: (-21, -9),
            ..ImageSpec::plain(IN_2X, PALETTE, 41, 22)
        }
        .record(),
        ImageSpec {
            offsets: (-30, -23),
            ..ImageSpec::plain(IN_4X, PALETTE, 70, 47)
        }
        .record(),
        ImageSpec {
            offsets: (-3, -4),
            ..ImageSpec::plain(OUT_2X, PALETTE, 12, 4)
        }
        .record(),
    ]);
    sprites.push(vec![
        ImageSpec {
            offsets: (-9, -5),
            ..ImageSpec::plain(NORMAL, PALETTE, 20, 10)
        }
        .record(),
        ImageSpec {
            offsets: (-12, -5),
            ..ImageSpec::plain(NORMAL, all, 23, 9)
        }
        .record(),
        ImageSpec {
            offsets: (-41, -20),
            ..ImageSpec::plain(IN_4X, all, 80, 50)
        }
        .record(),
        ImageSpec {
            offsets: (-1, -2),
            ..ImageSpec::plain(OUT_8X, all, 5, 5)
        }
        .record(),
    ]);
    sprites
}

fn build_v2_multi_image_records(all: u8, other: &[u8]) -> Vec<Vec<Vec<u8>>> {
    vec![
        vec![
            ImageSpec::plain(IN_4X, RGB | ALPHA, 30, 30).record(),
            ImageSpec::plain(IN_2X, RGB | ALPHA, 15, 15).record(),
        ],
        vec![
            ImageSpec {
                offsets: (3, 3),
                ..ImageSpec::plain(IN_2X, PALETTE, 15, 15)
            }
            .record(),
            ImageSpec::plain(NORMAL, PALETTE, 8, 8).record(),
        ],
        vec![
            ImageSpec::plain(NORMAL, PALETTE, 10, 10).record(),
            ImageSpec::plain(NORMAL, PALETTE, 12, 12).record(),
            ImageSpec::plain(IN_2X, PALETTE, 25, 25).record(),
            ImageSpec::plain(IN_2X, all, 25, 25).record(),
            ImageSpec::plain(IN_2X, all, 26, 26).record(),
            ImageSpec::plain(NORMAL, all, 12, 12).record(),
        ],
        vec![
            ImageSpec::plain(9, PALETTE, 10, 10).record(),
            ImageSpec::plain(NORMAL, PALETTE, 11, 11).record(),
        ],
        vec![
            ImageSpec::plain(NORMAL, PALETTE, 10, 10).record(),
            other.to_vec(),
        ],
        vec![
            ImageSpec {
                offsets: (-150, 0),
                kind: ROWS,
                ..ImageSpec::plain(NORMAL, PALETTE, 300, 12)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                offsets: (0, -45),
                kind: ROWS,
                ..ImageSpec::plain(NORMAL, all, 257, 90)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                kind: ROWS,
                ..ImageSpec::plain(NORMAL, all, 200, 100)
            }
            .record(),
        ],
    ]
}

fn build_v2_malformed_records(all: u8, other: &[u8]) -> Vec<Vec<Vec<u8>>> {
    vec![
        vec![
            ImageSpec {
                kind: ROWS,
                size: Some(0x0500_0000),
                ..ImageSpec::plain(NORMAL, PALETTE, 4, 4)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                data: Some(b"a".to_vec()),
                ..ImageSpec::plain(NORMAL, PALETTE, 40000, 1)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                data: Some(b"a".to_vec()),
                ..ImageSpec::plain(NORMAL, PALETTE, 1, 40000)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                more: 2,
                ..ImageSpec::plain(NORMAL, PALETTE, 4, 4)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                kind: ROWS,
                data: Some([&60000_u16.to_le_bytes()[..], b"\x80\x00"].concat()),
                ..ImageSpec::plain(NORMAL, PALETTE, 4, 1)
            }
            .record(),
            other.to_vec(),
        ],
        vec![
            ImageSpec {
                kind: ROWS,
                data: Some([&2_u16.to_le_bytes()[..], b"\x85\x00abcdefgh"].concat()),
                ..ImageSpec::plain(NORMAL, PALETTE, 4, 1)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                data: Some(grf_pixels(60, 9)),
                ..ImageSpec::plain(NORMAL, PALETTE, 9, 9)
            }
            .record(),
        ],
        vec![
            ImageSpec {
                data: Some(grf_pixels(60, 9)),
                ..ImageSpec::plain(NORMAL, all, 9, 9)
            }
            .record(),
            ImageSpec {
                data: Some(grf_pixels(60, 9)),
                ..ImageSpec::plain(NORMAL, PALETTE, 9, 9)
            }
            .record(),
        ],
    ]
}

fn build_new_section_records() -> Vec<Vec<Vec<u8>>> {
    let all = RGB | ALPHA | PALETTE;
    let other = [&3_u32.to_le_bytes()[..], b"\xff\x00\x00"].concat();
    let mut sprites = build_v2_zoom_and_palette_records(all);
    sprites.extend(build_v2_multi_image_records(all, &other));
    sprites.extend(build_v2_malformed_records(all, &other));
    sprites
}

fn build_grf_file(identifier: [u8; 4], sprites: Vec<GrfEntry>, container: u8) -> Vec<u8> {
    let mut actions = Vec::with_capacity(sprites.len() + 2);
    let mut info = Vec::new();
    info.extend_from_slice(&[0x08, 0x08]);
    info.extend_from_slice(&identifier);
    info.extend_from_slice(b"Interpreter fixture\0Loading test\0");
    actions.push(GrfEntry::Action(info));
    let mut act1 = vec![0x01, 0x00, 0x01, 0xFF];
    act1.extend_from_slice(&u16::try_from(sprites.len()).expect("u16").to_le_bytes());
    actions.push(GrfEntry::Action(act1));
    actions.extend(sprites);

    let push_len = |buf: &mut Vec<u8>, n: usize| {
        if container == 2 {
            buf.extend_from_slice(&u32::try_from(n).expect("u32").to_le_bytes());
        } else {
            buf.extend_from_slice(&u16::try_from(n).expect("u16").to_le_bytes());
        }
    };
    let mut body = Vec::new();
    push_len(&mut body, 4);
    body.push(0xFF);
    body.extend_from_slice(&u32::try_from(actions.len()).expect("u32").to_le_bytes());
    for entry in actions {
        match entry {
            GrfEntry::Action(data) => {
                push_len(&mut body, data.len());
                body.push(0xFF);
                body.extend_from_slice(&data);
            }
            GrfEntry::Raw(bytes) => body.extend_from_slice(&bytes),
        }
    }
    push_len(&mut body, 0);
    if container == 1 {
        return body;
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"\x00\x00GRF\x82\r\n\x1a\n");
    out.extend_from_slice(&u32::try_from(body.len() + 1).expect("u32").to_le_bytes());
    out.push(0);
    out.extend_from_slice(&body);
    out.extend_from_slice(&0_u32.to_le_bytes());
    out
}

fn build_v2_grf(identifier: [u8; 4]) -> Vec<u8> {
    let section_sprites = build_new_section_records();
    let reference = |ident: u32| {
        let mut raw = Vec::with_capacity(9);
        raw.extend_from_slice(&4_u32.to_le_bytes());
        raw.push(0xFD);
        raw.extend_from_slice(&ident.to_le_bytes());
        GrfEntry::Raw(raw)
    };
    let mut entries = Vec::new();
    for id in 1..=u32::try_from(section_sprites.len()).expect("u32") {
        entries.push(reference(id));
    }
    entries.push(reference(3));
    entries.push(reference(5000));
    entries.push(reference(0));
    entries.push(GrfEntry::Raw(
        [&1_u32.to_le_bytes()[..], b"\xff\x00"].concat(),
    ));
    entries.extend(recolour_entries());
    entries.push(reference(1));
    let mut contents = build_grf_file(identifier, entries, 2);
    contents.truncate(contents.len() - 4);
    for (idx, images) in section_sprites.into_iter().enumerate() {
        let ident = u32::try_from(idx + 1).expect("u32");
        for img in images {
            contents.extend_from_slice(&ident.to_le_bytes());
            contents.extend_from_slice(&img);
        }
    }
    contents.extend_from_slice(&0_u32.to_le_bytes());
    contents
}

/// Write `dos-1.grf`, `dos-2.grf`, `win-1.grf`, `win-2.grf` into `dir/newgrf/`.
pub(crate) fn write_sprite_cache_grfs(dir: &TestDir) {
    for (idx, palette) in ["dos", "win"].into_iter().enumerate() {
        let d = b'0' + u8::try_from(idx).expect("idx");
        dir.write(
            &format!("newgrf/{palette}-1.grf"),
            &build_grf_file([b'S', b'C', b'1', d], build_old_entries(), 1),
        );
        dir.write(
            &format!("newgrf/{palette}-2.grf"),
            &build_v2_grf([b'S', b'C', b'2', d]),
        );
    }
}

/* --- Synthetic BDF / strikes.ttf / Fontconfig XML (matches fonts_capture.py byte-for-byte) --- */

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Synthetic bitmap font matching `fonts_capture.py:bdf`.
pub(crate) fn bdf_font(registry: &str, encoding: &str, codes: &[u32]) -> String {
    let mut out = format!(
        "STARTFONT 2.1\n\
         FONT -Test-{registry} Bitmap-Medium-R-Normal--12-120-75-75-P-70-{registry}-{encoding}\n\
         SIZE 12 75 75\n\
         FONTBOUNDINGBOX 11 12 -1 -3\n\
         STARTPROPERTIES 7\n\
         FAMILY_NAME \"{registry} Bitmap\"\n\
         WEIGHT_NAME \"Medium\"\n\
         PIXEL_SIZE 12\n\
         FONT_ASCENT 9\n\
         FONT_DESCENT 3\n\
         CHARSET_REGISTRY \"{registry}\"\n\
         CHARSET_ENCODING \"{encoding}\"\n\
         ENDPROPERTIES\n\
         CHARS {}\n",
        codes.len()
    );
    for &code in codes {
        let width = 3 + code % 9;
        let height = 5 + code % 7;
        let mask: u16 = ((0xFFFF_u32 << (16 - width)) & 0xFFFF) as u16;
        let _ = writeln!(
            out,
            "STARTCHAR char{code}\nENCODING {code}\nSWIDTH {} 0\nDWIDTH {} 0\nBBX {width} {height} {} {}\nBITMAP",
            (width + 1) * 80,
            width + 1,
            (code % 3).cast_signed() - 1,
            -(code % 4).cast_signed(),
        );
        for row in 0..height {
            let bits =
                u16::try_from((((0xB6D9_u32.wrapping_mul(row + code)) & 0xFFFF) >> 1) | 0x8000)
                    .expect("16-bit row");
            let hex = format!("{:04X}", bits & mask);
            let _ = writeln!(out, "{}", if width > 8 { &hex } else { &hex[..2] });
        }
        out.push_str("ENDCHAR\n");
    }
    out.push_str("ENDFONT\n");
    out
}

fn build_strikes_ebdt_eblc(sizes: &[u8], count: u16) -> (Vec<u8>, Vec<u8>) {
    let mut images = 0x0002_0000_u32.to_be_bytes().to_vec();
    let mut tables = Vec::new();
    let mut headers = Vec::new();
    for &size in sizes {
        let width = size / 2;
        let height = size - 2;
        let length = (usize::from(width) * usize::from(height)).div_ceil(8);
        let start = 8 + 48 * sizes.len() + tables.len();
        let mut subtable = Vec::new();
        for v in [2_u16, 5] {
            subtable.extend_from_slice(&v.to_be_bytes());
        }
        subtable.extend_from_slice(&u32::try_from(images.len()).expect("u32").to_be_bytes());
        subtable.extend_from_slice(&u32::try_from(length).expect("u32").to_be_bytes());
        subtable.extend_from_slice(&[height, width, 1, height - 2, width + 2, 0, 0, size]);
        let mut array = Vec::new();
        array.extend_from_slice(&1_u16.to_be_bytes());
        array.extend_from_slice(&count.to_be_bytes());
        array.extend_from_slice(&8_u32.to_be_bytes());
        let tbl_len = array.len() + subtable.len();
        tables.extend_from_slice(&array);
        tables.extend_from_slice(&subtable);
        for glyph in 1..=usize::from(count) {
            for i in 0..length {
                images.push(
                    u8::try_from((i * 91 + usize::from(size) * glyph) & 0xFF).expect("masked byte"),
                );
            }
        }
        headers.extend_from_slice(&u32::try_from(start).expect("u32").to_be_bytes());
        headers.extend_from_slice(&u32::try_from(tbl_len).expect("u32").to_be_bytes());
        headers.extend_from_slice(&1_u32.to_be_bytes());
        headers.extend_from_slice(&0_u32.to_be_bytes());
        let line = [
            size.wrapping_sub(3),
            253_u8,
            width + 2,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        headers.extend_from_slice(&line);
        headers.extend_from_slice(&line);
        headers.extend_from_slice(&1_u16.to_be_bytes());
        headers.extend_from_slice(&count.to_be_bytes());
        headers.extend_from_slice(&[size, size, 1, 1]);
    }
    let mut eblc = 0x0002_0000_u32.to_be_bytes().to_vec();
    eblc.extend_from_slice(&u32::try_from(sizes.len()).expect("u32").to_be_bytes());
    eblc.extend_from_slice(&headers);
    eblc.extend_from_slice(&tables);
    (images, eblc)
}

fn build_strikes_metadata_tables(first: u16, count: u16) -> [(&'static [u8; 4], Vec<u8>); 6] {
    let mut cmap = Vec::new();
    for v in [
        4_u16,
        32,
        0,
        4,
        4,
        1,
        0,
        first + count - 1,
        0xFFFF,
        0,
        first,
        0xFFFF,
        1_u16.wrapping_sub(first),
        1,
        0,
        0,
    ] {
        cmap.extend_from_slice(&v.to_be_bytes());
    }
    let mut cmap_tbl = Vec::new();
    for v in [0_u16, 1, 3, 1] {
        cmap_tbl.extend_from_slice(&v.to_be_bytes());
    }
    cmap_tbl.extend_from_slice(&12_u32.to_be_bytes());
    cmap_tbl.extend_from_slice(&cmap);

    let utf16be = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let n1 = utf16be("Test Strikes");
    let n2 = utf16be("Regular");
    let mut name = Vec::new();
    for v in [
        0_u16,
        2,
        30,
        3,
        1,
        0x409,
        1,
        u16::try_from(n1.len()).expect("u16"),
        0,
        3,
        1,
        0x409,
        2,
        u16::try_from(n2.len()).expect("u16"),
        u16::try_from(n1.len()).expect("u16"),
    ] {
        name.extend_from_slice(&v.to_be_bytes());
    }
    name.extend_from_slice(&n1);
    name.extend_from_slice(&n2);

    let mut head = Vec::new();
    for v in [0x0001_0000_u32, 0x0001_0000, 0, 0x5F0F_3CF5] {
        head.extend_from_slice(&v.to_be_bytes());
    }
    for v in [0_u16, 1000] {
        head.extend_from_slice(&v.to_be_bytes());
    }
    head.extend_from_slice(&[0_u8; 16]);
    for v in [0_i16, -200, 800, 800] {
        head.extend_from_slice(&v.to_be_bytes());
    }
    for v in [0_u16, 6] {
        head.extend_from_slice(&v.to_be_bytes());
    }
    for v in [2_i16, 0, 0] {
        head.extend_from_slice(&v.to_be_bytes());
    }

    let mut hhea = 0x0001_0000_u32.to_be_bytes().to_vec();
    for v in [800_i16, -200, 0] {
        hhea.extend_from_slice(&v.to_be_bytes());
    }
    hhea.extend_from_slice(&600_u16.to_be_bytes());
    hhea.extend_from_slice(&[0_u8; 22]);
    hhea.extend_from_slice(&1_u16.to_be_bytes());

    let mut hmtx = Vec::new();
    hmtx.extend_from_slice(&600_u16.to_be_bytes());
    hmtx.extend_from_slice(&0_i16.to_be_bytes());
    hmtx.extend_from_slice(&vec![0_u8; 2 * usize::from(count)]);

    let mut maxp = 0x0000_5000_u32.to_be_bytes().to_vec();
    maxp.extend_from_slice(&(count + 1).to_be_bytes());

    [
        (b"cmap", cmap_tbl),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"maxp", maxp),
        (b"name", name),
    ]
}

/// Synthetic bitmap-only TrueType font matching `fonts_capture.py:strikes`.
pub(crate) fn strikes_ttf(sizes: &[u8]) -> Vec<u8> {
    let first: u16 = u16::from(b'A');
    let count: u16 = 3;
    let (images, eblc) = build_strikes_ebdt_eblc(sizes, count);
    let [cmap, head, hhea, hmtx, maxp, name] = build_strikes_metadata_tables(first, count);
    let entries: [(&[u8; 4], Vec<u8>); 8] = [
        (b"EBDT", images),
        (b"EBLC", eblc),
        cmap,
        head,
        hhea,
        hmtx,
        maxp,
        name,
    ];
    let mut dir = 0x0001_0000_u32.to_be_bytes().to_vec();
    for v in [8_u16, 128, 3, 0] {
        dir.extend_from_slice(&v.to_be_bytes());
    }
    let mut data = Vec::new();
    for (tag, content) in entries {
        let offset = 12 + 16 * 8 + data.len();
        dir.extend_from_slice(tag);
        dir.extend_from_slice(&0_u32.to_be_bytes());
        dir.extend_from_slice(&u32::try_from(offset).expect("u32").to_be_bytes());
        dir.extend_from_slice(&u32::try_from(content.len()).expect("u32").to_be_bytes());
        data.extend_from_slice(&content);
        let pad = (4 - content.len() % 4) % 4;
        data.extend(std::iter::repeat_n(0_u8, pad));
    }
    dir.extend_from_slice(&data);
    dir
}

struct CopyFontSpec {
    name: &'static str,
    filename: &'static str,
    props: &'static [(&'static str, Option<i32>)],
}

const COPY_FONT_SPECS: [CopyFontSpec; 7] = [
    CopyFontSpec {
        name: "Bold",
        filename: "Copy-Bold.ttf",
        props: &[("spacing", Some(100)), ("weight", Some(200))],
    },
    CopyFontSpec {
        name: "Regular",
        filename: "Copy-Regular.ttf",
        props: &[("spacing", Some(100)), ("weight", Some(75))],
    },
    CopyFontSpec {
        name: "Medium",
        filename: "Copy-Medium.ttf",
        props: &[("spacing", Some(100)), ("weight", Some(100))],
    },
    CopyFontSpec {
        name: "Slanted",
        filename: "Copy-Slanted.ttf",
        props: &[
            ("spacing", Some(100)),
            ("weight", Some(100)),
            ("slant", Some(100)),
        ],
    },
    CopyFontSpec {
        name: "No Slant",
        filename: "Copy-No-Slant.ttf",
        props: &[
            ("spacing", Some(100)),
            ("weight", Some(100)),
            ("slant", None),
        ],
    },
    CopyFontSpec {
        name: "No Weight",
        filename: "Copy-No-Weight.ttf",
        props: &[("spacing", Some(100)), ("weight", None)],
    },
    CopyFontSpec {
        name: "Dual",
        filename: "Copy-Dual.ttf",
        props: &[("spacing", Some(90)), ("weight", Some(210))],
    },
];

fn write_fontconfig_xml(dir: &TestDir, sans: &[u8]) -> PathBuf {
    let installed = dir.path().join("installed");
    let mut rules = String::new();
    for (fname, weight) in [
        ("OpenTTD-Small.ttf", 50),
        ("OpenTTD-Mono.ttf", 120),
        ("OpenTTD-Sans.ttf", 150),
    ] {
        let file = xml_escape(&installed.join(fname).to_string_lossy());
        let _ = writeln!(
            rules,
            "<match target=\"scan\"><test name=\"file\"><string>{file}</string></test><edit name=\"weight\" mode=\"assign\"><int>{weight}</int></edit></match>"
        );
    }
    for spec in COPY_FONT_SPECS {
        dir.write(&format!("installed/{}", spec.filename), sans);
        let file = xml_escape(&installed.join(spec.filename).to_string_lossy());
        let _ = write!(
            rules,
            "<match target=\"scan\"><test name=\"file\"><string>{file}</string></test><edit name=\"family\"><string>Copy {}</string></edit>",
            spec.name,
        );
        for &(key, val) in spec.props {
            match val {
                None => {
                    let _ = write!(rules, "<edit name=\"{key}\" mode=\"delete_all\"/>");
                }
                Some(n) => {
                    let _ = write!(
                        rules,
                        "<edit name=\"{key}\" mode=\"assign\"><int>{n}</int></edit>"
                    );
                }
            }
        }
        rules.push_str("</match>\n");
    }
    let conf = format!(
        "<?xml version=\"1.0\"?>\n\
         <fontconfig>\n\
         <dir>{}</dir>\n\
         <cachedir prefix=\"xdg\">fontconfig</cachedir>\n\
         {rules}</fontconfig>\n",
        xml_escape(&installed.to_string_lossy()),
    );
    dir.write("fonts.conf", conf.as_bytes());
    dir.path().join("fonts.conf")
}

/// Write `installed/`, `files/`, `personal-font.ttf`, and `fonts.conf` inside `dir`, matching
/// `fonts_capture.py:write_fonts` byte-for-byte.
pub(crate) fn write_font_fixtures(dir: &TestDir) -> PathBuf {
    let media = repo_root().join("media/baseset");
    let sans = std::fs::read(media.join("OpenTTD-Sans.ttf")).expect("OpenTTD-Sans.ttf");
    for name in OWN_FONTS {
        let content = std::fs::read(media.join(name)).expect("font file");
        dir.write(&format!("installed/{name}"), &content);
    }
    dir.write("personal-font.ttf", &sans);

    let conf_path = write_fontconfig_xml(dir, &sans);
    dir.write("files/truncated.ttf", &sans[..100]);
    dir.write("files/nameless.ttf", &sans[..sans.len() / 3]);
    dir.write("files/text.ttf", b"This is no font.\n");

    let mut codes: Vec<u32> = (0x20..0x5B).collect();
    codes.push(0xE9);
    dir.write(
        "files/unicode.bdf",
        bdf_font("ISO10646", "1", &codes).as_bytes(),
    );
    dir.write(
        "files/own-encoding.bdf",
        bdf_font("TEST", "0", &codes).as_bytes(),
    );
    dir.write("files/strikes.ttf", &strikes_ttf(&[10, 16, 24, 40]));

    let mut layout_codes: Vec<u32> = (0x20..0x7F).collect();
    layout_codes.extend([0xE9, 0xFC]);
    layout_codes.extend(0x5D0..0x5EB);
    layout_codes.extend(0x621..0x653);
    layout_codes.extend(0xE01..0xE3B);
    layout_codes.extend(0xE3F..0xE5C);
    layout_codes.extend(0xFE70..0xFEFD);
    dir.write(
        "files/layout.bdf",
        bdf_font("ISO10646", "1", &layout_codes).as_bytes(),
    );
    conf_path
}

#[cfg(all(unix, feature = "freetype", feature = "fontconfig"))]
struct ProbeFontSpec<'a> {
    filename: &'static str,
    family: &'static str,
    bytes: &'a [u8],
    props: &'static [(&'static str, Option<i32>)],
}

/// Write a minimal deterministic Fontconfig fixture under `dir/probe/` where every eligible
/// missing-glyph font has weight distance `0` and every winning fallback font has weight distance
/// `50`, so every eligible font is mathematically guaranteed to be probed regardless of `FcFontList`
/// iteration order (matches `fonts_capture.py:write_probe_fonts` byte-for-byte).
#[cfg(all(unix, feature = "freetype", feature = "fontconfig"))]
pub(crate) fn write_probe_font_fixtures(dir: &TestDir) -> PathBuf {
    let media = repo_root().join("media/baseset");
    let sans = std::fs::read(media.join("OpenTTD-Sans.ttf")).expect("OpenTTD-Sans.ttf");
    let mut probe_en: Vec<u32> = (0x41..0x5B).collect();
    probe_en.extend(0x61..0x7B);
    probe_en.extend(0xC0..0x100);
    probe_en.extend(0x2018..0x201E);
    let probe_bdf = bdf_font("ISO10646", "1", &probe_en).into_bytes();
    let probe_dir = dir.path().join("probe");

    let specs = [
        ProbeFontSpec {
            filename: "Probe-Missing-Prop.bdf",
            family: "Probe Missing Prop",
            bytes: &probe_bdf,
            props: &[("spacing", Some(0)), ("weight", Some(100))],
        },
        ProbeFontSpec {
            filename: "Probe-Missing-Mono.bdf",
            family: "Probe Missing Mono",
            bytes: &probe_bdf,
            props: &[("spacing", Some(100)), ("weight", Some(100))],
        },
        ProbeFontSpec {
            filename: "Probe-Missing-Dual.bdf",
            family: "Probe Missing Dual",
            bytes: &probe_bdf,
            props: &[("spacing", Some(90)), ("weight", Some(80))],
        },
        ProbeFontSpec {
            filename: "Probe-Win.ttf",
            family: "Probe Win",
            bytes: &sans,
            props: &[("spacing", Some(90)), ("weight", Some(150))],
        },
        ProbeFontSpec {
            filename: "Probe-Slanted.ttf",
            family: "Probe Slanted",
            bytes: &sans,
            props: &[
                ("spacing", Some(90)),
                ("weight", Some(100)),
                ("slant", Some(100)),
            ],
        },
        ProbeFontSpec {
            filename: "Probe-No-Slant.ttf",
            family: "Probe No Slant",
            bytes: &sans,
            props: &[
                ("spacing", Some(90)),
                ("weight", Some(100)),
                ("slant", None),
            ],
        },
    ];

    let mut rules = String::new();
    for spec in specs {
        dir.write(&format!("probe/{}", spec.filename), spec.bytes);
        let file = xml_escape(&probe_dir.join(spec.filename).to_string_lossy());
        let _ = write!(
            rules,
            "<match target=\"scan\"><test name=\"file\"><string>{file}</string></test><edit name=\"family\"><string>{}</string></edit>",
            spec.family,
        );
        for &(key, val) in spec.props {
            match val {
                None => {
                    let _ = write!(rules, "<edit name=\"{key}\" mode=\"delete_all\"/>");
                }
                Some(n) => {
                    let _ = write!(
                        rules,
                        "<edit name=\"{key}\" mode=\"assign\"><int>{n}</int></edit>"
                    );
                }
            }
        }
        rules.push_str("</match>\n");
    }
    let conf = format!(
        "<?xml version=\"1.0\"?>\n\
         <fontconfig>\n\
         <dir>{}</dir>\n\
         <cachedir prefix=\"xdg\">fontconfig</cachedir>\n\
         {rules}</fontconfig>\n",
        xml_escape(&probe_dir.to_string_lossy()),
    );
    dir.write("fonts-probe.conf", conf.as_bytes());
    dir.path().join("fonts-probe.conf")
}

#[test]
fn font_fixture_builders_produce_well_formed_assets() {
    let dir = TestDir::new();
    let conf = write_font_fixtures(&dir);
    assert!(conf.is_file());
    assert!(
        dir.path()
            .join("files/strikes.ttf")
            .metadata()
            .expect("strikes.ttf metadata")
            .len()
            > 200
    );
    assert!(
        std::fs::read_to_string(dir.path().join("files/layout.bdf"))
            .expect("layout.bdf text")
            .contains("ENDFONT")
    );
}
