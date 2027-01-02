/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust sprite-cache parity test against `OpenTTD` 15.3 (`sprite-cache-oracle.txt`),
//! replacing `tools/simulation/sprite-cache-console.cpp` and `sprite_cache.py` (#1777).

use super::test_fixtures::{
    FNV_OFFSET, FNV_PRIME, digest_lines, fnv_update, install_full_loader, install_languages,
    install_test_baseset, write_sprite_cache_grfs,
};
use super::{
    SPRITE_CACHE_SIZE, SpriteCache, get_max_sprite_id, get_non_sprite, get_raw_sprite, get_sprite,
    get_sprite_local_id, get_sprite_type, gfx_clear_sprite_cache, increase_sprite_lru,
    origin_file_ptr, sprite_exists, with_cache,
};
use crate::blitter::{BuildFeatures, select_blitter_with};
use crate::debug::tests::{set_sprite_level, take as take_debug};
use crate::fileio_type::Subdirectory;
use crate::gfx_func::screen::{FONT_ZOOM, SCREEN, screen_size_changed};
use crate::gfx_type::{Colours, PixelColour, SpriteID, SpriteType};
use crate::gfxinit::{gfx_load_sprites, grf_services};
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::main_gui::setup_colour_gradients;
use crate::newgrf_config::{
    GRFConfig, GRFConfigFlag, GRFPalette, clear_grf_config_list, fill_grf_details, grfconfig,
    insert_grf_config, list_at, list_len, new_config,
};
use crate::oracle;
use crate::palette::{cur_palette, get_colour_gradient, get_contrast_colour, gfx_init_palettes};
use crate::palette_func::ColourShade;
use crate::settings_type::{settings_client, settings_game};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteComponent, SpriteEncoder};
use crate::sprites::{
    PALETTE_TO_RED, SPR_ASCII_SPACE, SPR_CLOSEBOX, SPR_IMG_QUERY, SPR_NEWGRFS_BASE,
};
use crate::test_kit::TestDir;
use crate::zoom_type::ZoomLevel;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fmt::Write as _;

const ORACLE: &str = include_str!("sprite-cache-oracle.txt");

/// Plain blitter build features covering `null`, `8bpp-optimized`, `32bpp-optimized`, `32bpp-anim`.
const PLAIN: BuildFeatures = BuildFeatures {
    with_dedicated: false,
    with_opengl: false,
    with_sse: false,
};

fn select(name: &str) {
    assert!(
        select_blitter_with(PLAIN, name.as_bytes()).is_some(),
        "select blitter {name}"
    );
}

/// FNV-1a digest matching `Digest` in `sprite-cache-console.cpp`.
struct SpriteDigest(u64);

impl SpriteDigest {
    const fn new() -> Self {
        Self(FNV_OFFSET)
    }

    fn byte(&mut self, b: u8) {
        self.0 = (self.0 ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }

    fn number(&mut self, n: u32) {
        for i in 0..4 {
            self.byte(((n >> (i * 8)) & 0xFF) as u8);
        }
    }

    fn bytes(&mut self, slice: &[u8]) {
        self.0 = fnv_update(self.0, slice);
    }
}

/// Encoder matching `DigestEncoder` in `sprite-cache-console.cpp`.
struct DigestEncoder {
    is_32bpp: bool,
    alignment: u32,
    digest: Cell<u64>,
}

impl DigestEncoder {
    const fn new(is_32bpp: bool, alignment: u32) -> Self {
        Self {
            is_32bpp,
            alignment,
            digest: Cell::new(FNV_OFFSET),
        }
    }
}

impl SpriteEncoder for DigestEncoder {
    fn is_32bpp_supported(&self) -> bool {
        self.is_32bpp
    }

    fn sprite_alignment(&self) -> u32 {
        self.alignment
    }

    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        let mut d = SpriteDigest(self.digest.get());
        d.byte(sprite_type.to_underlying());
        for zoom in ZoomLevel::range_inclusive(ZoomLevel::Begin, ZoomLevel::Max) {
            let level = &sprite[zoom];
            d.number(u32::from(level.width));
            d.number(u32::from(level.height));
            d.number(i32::from(level.x_offs).cast_unsigned());
            d.number(i32::from(level.y_offs).cast_unsigned());
            let colours = u8::from(level.colours.test(SpriteComponent::RGB))
                | (u8::from(level.colours.test(SpriteComponent::Alpha)) << 1)
                | (u8::from(level.colours.test(SpriteComponent::Palette)) << 2);
            d.byte(colours);
            for pixel in level.pixels() {
                d.bytes(&[pixel.r, pixel.g, pixel.b, pixel.a, pixel.m]);
            }
        }
        self.digest.set(d.0);
        // Allocate a minimal Sprite header via the caller's temporary buffer.
        let root = sprite.root();
        allocator.allocate_sprite(root, 0)
    }
}

/// Temporary `SpriteAllocator` backed by a `Vec<u8>`, matching `UniquePtrSpriteAllocator`.
struct VecAllocator {
    buf: Vec<u8>,
}

impl VecAllocator {
    const fn new() -> Self {
        Self { buf: Vec::new() }
    }

    #[expect(unsafe_code, reason = "allocator callback filling test Vec buffer")]
    extern "C" fn allocate(ctx: *mut c_void, size: usize) -> *mut c_void {
        // SAFETY: `ctx` points to a live `VecAllocator` for the duration of `get_raw_sprite`.
        let alloc = unsafe { &mut *ctx.cast::<Self>() };
        alloc.buf.resize(size.max(size_of::<Sprite>()), 0);
        alloc.buf.as_mut_ptr().cast()
    }

    fn as_sprite_allocator(&mut self) -> SpriteAllocator {
        SpriteAllocator {
            context: std::ptr::from_mut(self).cast(),
            allocate: Self::allocate,
        }
    }
}

fn decode_digests(id: SpriteID, r#type: SpriteType, is_brief: bool) -> String {
    let mut out = String::new();
    for is_32bpp in [false, true] {
        for alignment in [0_u32, 32] {
            if is_brief && is_32bpp != (alignment != 0) {
                continue;
            }
            let encoder = DigestEncoder::new(is_32bpp, alignment);
            let mut vec_alloc = VecAllocator::new();
            let mut allocator = vec_alloc.as_sprite_allocator();
            let _ = get_raw_sprite(id, r#type, Some(&mut allocator), Some(&encoder));
            let _ = write!(out, " {:016x}", encoder.digest.get());
        }
    }
    out
}

#[expect(
    unsafe_code,
    reason = "reads the cached sprite header and bytes returned by spritecache"
)]
fn stored_digest(id: SpriteID, r#type: SpriteType) -> String {
    let mut d = SpriteDigest::new();
    if r#type == SpriteType::Recolour {
        let ptr = get_non_sprite(id, r#type);
        // SAFETY: Recolour sprites always allocate at least 257 bytes.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, 257) };
        d.bytes(bytes);
    } else {
        let sprite = get_sprite(id, r#type);
        // SAFETY: `get_sprite` returns a live `Sprite` followed by `width * height` bytes for MapGen.
        unsafe {
            let len =
                size_of::<Sprite>() + usize::from((*sprite).width) * usize::from((*sprite).height);
            let bytes = std::slice::from_raw_parts(sprite.cast::<u8>(), len);
            d.bytes(bytes);
        }
    }
    format!(" {:016x}", d.0)
}

#[expect(
    unsafe_code,
    reason = "reads simplified filename of pinned origin SpriteFile"
)]
fn origin_name(id: SpriteID) -> String {
    let ptr = origin_file_ptr(id);
    if ptr.is_null() {
        return "-".to_owned();
    }
    // SAFETY: Cached `SpriteFile` pointers remain live until `gfx_init_sprite_mem`.
    String::from_utf8_lossy(unsafe { (*ptr).get_simplified_filename() }).into_owned()
}

/// Validate target-dependent `size_of::<SpriteCache>()` byte count and canonicalize to `(<bytes>)`.
fn canonicalize_sprite_debug(line: &str) -> String {
    let prefix = "[sprite:4] Increasing sprite cache to ";
    if let Some(rest) = line.strip_prefix(prefix)
        && let Some((items_str, tail)) = rest.split_once(" items (")
        && let Some(bytes_str) = tail.strip_suffix(" bytes)")
    {
        let items: usize = items_str.parse().expect("items count");
        let bytes: usize = bytes_str.parse().expect("bytes count");
        assert_eq!(
            bytes,
            items * size_of::<SpriteCache>(),
            "Increasing sprite cache byte count must match items * size_of::<SpriteCache>()"
        );
        return format!("{prefix}{items} items (<bytes>)");
    }
    line.to_owned()
}

fn take_sprite_debug() -> Vec<String> {
    take_debug()
        .into_iter()
        .filter(|(cat, _, _)| cat == "sprite")
        .map(|(_, level, msg)| {
            canonicalize_sprite_debug(&format!(
                "[sprite:{level}] {}",
                String::from_utf8_lossy(&msg)
            ))
        })
        .collect()
}

#[expect(
    unsafe_code,
    reason = "reads test GRFConfig status and cached sprite filenames"
)]
fn run_load_files() -> (Vec<String>, Vec<String>) {
    clear_grf_config_list(grfconfig());
    let mut load_rows = Vec::new();
    for (idx, name) in ["dos-1", "dos-2", "win-1", "win-2"].into_iter().enumerate() {
        let mut cfg = GRFConfig::new(NativeVec::from_vec(format!("{name}.grf").into_bytes()));
        cfg.palette = if name.starts_with("win") {
            GRFPalette::GRFP_GRF_WINDOWS.to_underlying()
                | GRFPalette::GRFP_USE_WINDOWS.to_underlying()
        } else {
            GRFPalette::GRFP_GRF_DOS.to_underlying() | GRFPalette::GRFP_USE_DOS.to_underlying()
        };
        let gc = new_config(cfg);
        let filled = fill_grf_details(grf_services(), gc, false, Subdirectory::NEWGRF_DIR);
        // SAFETY: `gc` is owned by this test until inserted into `_grfconfig`.
        unsafe { (*gc).flags.reset(GRFConfigFlag::InitOnly) };
        load_rows.push(format!("file {name} {filled}"));
        insert_grf_config(grfconfig(), idx, gc);
    }
    gfx_load_sprites();
    // Match `ReloadNewGRFData()` -> `ReInitAllWindows(true)` -> `get_scaled_sprite_size(SPR_CLOSEBOX)`
    // loading `SPR_CLOSEBOX` (#143) into the sprite cache as `Normal`, exercising both branches of
    // `HandleInvalidSpriteRequest` (`sc.ptr.is_null()` vs already loaded) during `font-glyphs`.
    let _ = get_sprite(SPR_CLOSEBOX, SpriteType::Normal);
    setup_colour_gradients();
    let debug = take_sprite_debug();
    for i in 0..list_len(grfconfig()) {
        // SAFETY: `_grfconfig` holds live configs for the duration of the test.
        let status = unsafe { (*list_at(grfconfig(), i)).status }.to_underlying();
        load_rows.push(format!("status {i} {status}"));
    }
    with_cache(|cache| {
        for file in &cache.files {
            let name = String::from_utf8_lossy(file.get().get_simplified_filename());
            load_rows.push(format!("cached {name}"));
        }
    });
    (load_rows, debug)
}

fn collect_base_rows() -> (Vec<String>, Vec<String>) {
    let max_id = get_max_sprite_id();
    let mut buckets: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for id in 0..max_id {
        if !sprite_exists(id) {
            continue;
        }
        let r#type = get_sprite_type(id);
        let is_decoded = matches!(r#type, SpriteType::Normal | SpriteType::Font);
        let suffix = if is_decoded {
            decode_digests(id, r#type, true)
        } else {
            stored_digest(id, r#type)
        };
        let line = format!(
            "SPRITES base {id} {} {} {}{suffix}",
            r#type.to_underlying(),
            origin_name(id),
            get_sprite_local_id(id),
        );
        buckets.entry(id / 256).or_default().push(line);
    }
    let mut rows = vec![format!("until {max_id}")];
    for (b, lines) in buckets {
        rows.push(format!(
            "{}..{} {}",
            b * 256,
            (b + 1) * 256,
            digest_lines(&lines)
        ));
    }
    (rows, take_sprite_debug())
}

fn collect_zoom_rows() -> (Vec<String>, [Vec<String>; 3]) {
    let saved = settings_client().gui.sprite_zoom_min.get();
    let mut rows = Vec::new();
    let mut debugs = [Vec::new(), Vec::new(), Vec::new()];
    for (idx, zoom) in [ZoomLevel::In4x, ZoomLevel::In2x, ZoomLevel::Normal]
        .into_iter()
        .enumerate()
    {
        settings_client().gui.sprite_zoom_min.set(zoom);
        let phase = format!("zoom-{}", zoom.to_underlying());
        let max_id = get_max_sprite_id();
        rows.push(format!("{phase} until {max_id}"));
        let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for id in SPR_NEWGRFS_BASE..max_id {
            if !sprite_exists(id) {
                continue;
            }
            let r#type = get_sprite_type(id);
            let fname = origin_name(id);
            let is_decoded = matches!(r#type, SpriteType::Normal | SpriteType::Font);
            let suffix = if is_decoded {
                decode_digests(id, r#type, false)
            } else {
                stored_digest(id, r#type)
            };
            let line = format!(
                "SPRITES {phase} {id} {} {fname} {}{suffix}",
                r#type.to_underlying(),
                get_sprite_local_id(id),
            );
            by_file.entry(fname).or_default().push(line);
        }
        for fname in ["dos-1", "dos-2", "win-1", "win-2"] {
            let group = by_file.get(fname).map_or(&[][..], Vec::as_slice);
            rows.push(format!("{phase} {fname} {}", digest_lines(group)));
        }
        debugs[idx] = take_sprite_debug();
    }
    settings_client().gui.sprite_zoom_min.set(saved);
    (rows, debugs)
}

#[expect(
    unsafe_code,
    reason = "temporarily sets _font_zoom to ZoomLevel::Normal for font glyph check"
)]
fn collect_wrong_rows() -> (Vec<String>, Vec<String>) {
    const GLYPH: SpriteID = SPR_ASCII_SPACE + 33;
    let mut rows = Vec::new();
    let push_wrong = |rows: &mut Vec<String>, name: &str, id: SpriteID, r#type: SpriteType| {
        let digests = decode_digests(id, r#type, false);
        rows.push(format!(
            "wrong {name}{digests} {}",
            get_sprite_type(id).to_underlying()
        ));
    };
    for _ in 0..2 {
        push_wrong(&mut rows, "recolour", PALETTE_TO_RED, SpriteType::Normal);
        rows.push(format!(
            "wrong normal {}",
            stored_digest(SPR_IMG_QUERY, SpriteType::Recolour)
        ));
        push_wrong(
            &mut rows,
            "missing",
            get_max_sprite_id() + 5,
            SpriteType::Normal,
        );
        push_wrong(&mut rows, "font", PALETTE_TO_RED, SpriteType::Font);
        push_wrong(&mut rows, "glyph", GLYPH, SpriteType::Font);
        push_wrong(&mut rows, "glyph as normal", GLYPH, SpriteType::Normal);
    }
    // SAFETY: Process-isolated test; restores previous `_font_zoom` before returning.
    let saved_zoom = unsafe { FONT_ZOOM.get().replace(ZoomLevel::Normal) };
    let mut font_lines = Vec::with_capacity(224);
    for id in SPR_ASCII_SPACE..(SPR_ASCII_SPACE + 224) {
        font_lines.push(format!(
            "SPRITES font {id}{}",
            decode_digests(id, SpriteType::Font, false)
        ));
    }
    // SAFETY: Restores `_font_zoom`.
    unsafe { FONT_ZOOM.get().write(saved_zoom) };
    rows.push(format!("font-glyphs {}", digest_lines(&font_lines)));
    (rows, take_sprite_debug())
}

#[expect(
    unsafe_code,
    reason = "reads the global palette snapshot in isolated test"
)]
fn collect_palette_rows() -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let saved_land = settings_game().game_creation.landscape.get();
    let mut palette_rows = Vec::new();
    for blitter in ["32bpp-optimized", "8bpp-optimized", "32bpp-anim"] {
        select(blitter);
        for land in [LandscapeType::Temperate, LandscapeType::Toyland] {
            settings_game().game_creation.landscape.set(land);
            let mut lines = Vec::with_capacity(512);
            for step in 0..512 {
                gfx_init_palettes();
                // SAFETY: Process-isolated test owns `_cur_palette`; borrow ends before next call.
                let pal = unsafe { &*cur_palette() };
                let mut d = SpriteDigest::new();
                for colour in pal.palette {
                    d.number(colour.data());
                }
                lines.push(format!(
                    "SPRITES palette {blitter} {} {step} {:016x} {} {}",
                    land.to_underlying(),
                    d.0,
                    pal.first_dirty,
                    pal.count_dirty,
                ));
            }
            palette_rows.push(format!(
                "{blitter} {} {}",
                land.to_underlying(),
                digest_lines(&lines)
            ));
        }
    }
    settings_game().game_creation.landscape.set(saved_land);

    let mut contrast_rows = Vec::new();
    for threshold in [0_u8, 73, 128] {
        let mut line = format!("SPRITES contrast {threshold}");
        for i in 0..=255_u8 {
            let _ = write!(
                line,
                " {}",
                get_contrast_colour(PixelColour { p: i }, threshold).to_underlying()
            );
        }
        contrast_rows.push(format!("{threshold} {}", digest_lines(&[line])));
    }

    let mut gradient_rows = Vec::new();
    for c in Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying() {
        let mut line = format!("{c}");
        for s in ColourShade::SHADE_BEGIN.to_underlying()..ColourShade::SHADE_END.to_underlying() {
            let p =
                get_colour_gradient(Colours::from_underlying(c), ColourShade::from_underlying(s)).p;
            let _ = write!(line, " {p}");
        }
        gradient_rows.push(line);
    }
    (
        palette_rows,
        contrast_rows,
        gradient_rows,
        take_sprite_debug(),
    )
}

#[expect(
    unsafe_code,
    reason = "configures _screen and _sprite_cache_size for eviction check"
)]
fn run_fill_and_evict() -> Vec<String> {
    // SAFETY: Process-isolated test; mirrors `Fill()` in `sprite-cache-console.cpp`.
    unsafe {
        (*SCREEN.get()).width = 0;
        (*SCREEN.get()).height = 0;
        SPRITE_CACHE_SIZE.get().write(1);
    }
    screen_size_changed();
    select("32bpp-optimized");
    gfx_clear_sprite_cache();
    for id in 0..get_max_sprite_id() {
        let r#type = get_sprite_type(id);
        if sprite_exists(id) && r#type != SpriteType::Invalid {
            let _ = get_raw_sprite(id, r#type, None, None);
        }
    }
    increase_sprite_lru();
    let debug = take_sprite_debug();
    assert!(
        debug
            .iter()
            .any(|line| line.contains("DeleteEntriesFromSpriteCache")),
        "eviction debug line must fire in Fill()"
    );
    debug
}

#[test]
fn sprite_cache_matches_pinned_original_oracle() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let sections = oracle::parse(ORACLE);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english"]);
    write_sprite_cache_grfs(&dir);
    select("null");
    // OpenTTD 15.3 advances `_palette_animation_counter` four times during `-g` startup before
    // `game_start.scr` runs `LoadFiles` (startup `GfxInitPalettes`, empty world, intro fallback
    // world, and `-g` world generation); `run_load_files()` adds the fifth via `gfx_load_sprites()`.
    for _ in 0..4 {
        gfx_init_palettes();
    }
    let _ = take_debug();
    set_sprite_level(6);

    let (load_rows, load_dbg) = run_load_files();
    let (base_rows, base_dbg) = collect_base_rows();
    let (zoom_rows, [z0_dbg, z1_dbg, z2_dbg]) = collect_zoom_rows();
    let (wrong_rows, wrong_dbg) = collect_wrong_rows();
    let (palette_rows, contrast_rows, gradient_rows, pal_dbg) = collect_palette_rows();
    let fill_dbg = run_fill_and_evict();

    let check = |sec: &str, rows: Vec<String>| {
        oracle::check(
            &sections,
            sec,
            rows.into_iter()
                .enumerate()
                .map(|(i, row)| (format!("{sec}[{i}]"), row)),
        );
    };
    check("load", load_rows);
    check("base", base_rows);
    check("zoom", zoom_rows);
    check("wrong", wrong_rows);
    check("palette", palette_rows);
    check("contrast", contrast_rows);
    check("gradient", gradient_rows);

    let debug_rows = [
        ("load", load_dbg),
        ("base", base_dbg),
        ("zoom-0", z0_dbg),
        ("zoom-1", z1_dbg),
        ("zoom-2", z2_dbg),
        ("wrong", wrong_dbg),
        ("palettes", pal_dbg),
        ("fill", fill_dbg),
    ]
    .into_iter()
    .map(|(phase, lines)| {
        (
            phase.to_owned(),
            format!("{phase} {}", digest_lines(&lines)),
        )
    });
    oracle::check(&sections, "debug", debug_rows);
}
