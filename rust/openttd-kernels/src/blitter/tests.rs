/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The registry's rules, and every ported blitter against the original's pixels and encoded
//! sprites (`oracle.txt`). The inputs are those of `tools/oracle-recipes/blitters.patch`, in the
//! same order.

use super::*;
use crate::game_state::GameState;
use crate::gfx_type::Colour;
use crate::oracle;
use crate::spriteloader::{self, CommonPixel, SpriteCollMap, SpriteComponent, SpriteComponents};
use crate::test_kit::{FixtureGuard, FixtureLock};
use crate::zoom_func::un_scale_by_zoom;
use std::sync::atomic::AtomicI8;

pub(crate) const ORACLE: &str = include_str!("oracle.txt");

/// Held by each test that uses the bound table, its statics or the static encoding buffer.
static LOCK: FixtureLock = FixtureLock::new();
static SCREEN: GameState<DrawPixelInfo> = GameState::new(DrawPixelInfo {
    dst_ptr: std::ptr::null_mut(),
    left: 0,
    top: 0,
    width: 40,
    height: 30,
    pitch: PITCH,
    zoom: ZoomLevel::MIN,
});
/// `gui.zoom_min` and `gui.zoom_max`.
static ZOOM: [AtomicI8; 2] = [AtomicI8::new(0), AtomicI8::new(0)];
static SETTINGS: GameState<SettingAddresses> = GameState::new(SettingAddresses {
    zoom_min: ZOOM[0].as_ptr(),
    zoom_max: ZOOM[1].as_ptr(),
    ..SettingAddresses::NULL
});
static TABLE: GameState<Services> = GameState::new(Services {
    get_non_sprite: recolour_sprite,
    screen: SCREEN.get(),
    settings: SETTINGS.get(),
    ..Services::TEST_TABLE
});
static RECOLOUR: GameState<[u8; 257]> = GameState::new([0; 257]);

/// The recolour sprite of a palette: 256 colours after the first byte.
#[expect(unsafe_code, reason = "fills the static under the fixture's lock")]
extern "C" fn recolour_sprite(sprite: PaletteID, sprite_type: SpriteType) -> *const u8 {
    assert_eq!(sprite_type, SpriteType::Recolour);
    // SAFETY: The caller holds `LOCK`.
    let table = unsafe { &mut *RECOLOUR.get() };
    for (i, entry) in (0u32..).zip(&mut table[1..]) {
        *entry = low_byte(i.wrapping_mul(37).wrapping_add(sprite));
    }
    table.as_ptr()
}

fn fixture() -> FixtureGuard {
    let guard = LOCK.lock();
    SERVICES.exchange(TABLE.get());
    guard
}

fn set_zoom_range(min: ZoomLevel, max: ZoomLevel) {
    ZOOM[0].store(min.to_underlying(), Ordering::Relaxed);
    ZOOM[1].store(max.to_underlying(), Ordering::Relaxed);
}

fn low_byte(value: u32) -> u8 {
    value.to_le_bytes()[0]
}

/// Generator of every input.
struct Input(u32);
impl Input {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(2_654_435_761) | 1)
    }
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn bytes(mut self, count: usize) -> Vec<u8> {
        std::iter::repeat_with(|| low_byte(self.next() >> 11))
            .take(count)
            .collect()
    }
}

/// FNV-1a of 64 bits.
pub(crate) struct Digest(u64);
impl Digest {
    pub(crate) const fn new() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }
    pub(crate) fn bytes(&mut self, data: &[u8]) {
        for &byte in data {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }
    fn number(&mut self, n: i64) {
        self.bytes(&n.to_le_bytes());
    }
    pub(crate) fn text(&self) -> String {
        format!("{:016x}", self.0)
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Opaque,
    Mixed,
    Remap,
    Clear,
    Runs,
}
use Shape::{Clear, Mixed, Opaque, Remap, Runs};

const SPRITES: [(&str, Shape, u16, u16); 17] = [
    ("opaque", Opaque, 64, 31),
    ("mixed", Mixed, 64, 33),
    ("remap", Remap, 65, 32),
    ("clear", Clear, 17, 9),
    ("runs", Runs, 3580, 2),
    ("longest", Runs, 65535, 1),
    ("w1", Mixed, 1, 9),
    ("w2", Remap, 2, 9),
    ("w3", Mixed, 3, 9),
    ("w4", Remap, 4, 9),
    ("w5", Mixed, 5, 9),
    ("w6", Remap, 6, 9),
    ("w7", Mixed, 7, 9),
    ("w8", Remap, 8, 9),
    ("w9", Mixed, 9, 9),
    ("w17", Remap, 17, 11),
    ("w300", Mixed, 300, 7),
];

/// Lengths of the runs of `Runs`, coloured and transparent in turn, on both sides of what one
/// count holds.
const RUN_LENGTHS: [usize; 12] = [255, 255, 256, 256, 257, 257, 1, 1, 510, 510, 511, 511];

fn run_is_coloured(x: usize) -> bool {
    let mut x = x % RUN_LENGTHS.iter().sum::<usize>();
    for (run, length) in RUN_LENGTHS.into_iter().enumerate() {
        if x < length {
            return run % 2 == 0;
        }
        x -= length;
    }
    unreachable!("x lies in one of the runs")
}

fn make_pixel(shape: Shape, input: &mut Input, x: usize) -> CommonPixel {
    let colour = input.next().to_le_bytes();
    let kind = input.next();
    let mut p = CommonPixel {
        r: colour[0],
        g: colour[1],
        b: colour[2],
        a: 255,
        m: colour[3],
    };
    match shape {
        Opaque => {}
        Mixed => {
            if kind & 0x300 == 0 {
                p.a = low_byte(kind);
            }
            if kind & 0xC00 == 0 {
                p = CommonPixel::default();
            }
            if kind & 0x3000 == 0 {
                p.m = 0;
            }
        }
        Remap => {
            p.m |= 1;
            if kind & 0x300 == 0 {
                (p.r, p.g, p.b) = (0, 0, 0);
            }
            if kind & 0xC00 == 0 {
                p.a = low_byte(kind);
            }
        }
        Clear => p = CommonPixel::default(),
        Runs => {
            if run_is_coloured(x) {
                p.m |= 1;
            } else {
                p = CommonPixel::default();
            }
        }
    }
    p
}

/// Every zoom level.
fn zoom_levels() -> impl Iterator<Item = ZoomLevel> {
    ZoomLevel::range_inclusive(ZoomLevel::MIN, ZoomLevel::MAX)
}

fn scaled(size: u16, zoom: ZoomLevel) -> u16 {
    u16::try_from(un_scale_by_zoom(i32::from(size), zoom)).unwrap()
}

/// A generated sprite with different pixels at each zoom level, which `sprites` points to.
struct Collection {
    _pixels: Vec<Vec<CommonPixel>>,
    sprites: SpriteCollection,
}
impl Collection {
    fn new(index: usize) -> Self {
        let (_, shape, width, height) = SPRITES[index];
        let index = i16::try_from(index).unwrap();
        let mut input = Input::new(u32::try_from(index).unwrap() + 1);
        let colours = SpriteComponents::default()
            .set(SpriteComponent::RGB)
            .set(SpriteComponent::Alpha)
            .set(SpriteComponent::Palette);
        let mut sprites = SpriteCollMap::from(
            [spriteloader::Sprite {
                height: 0,
                width: 0,
                x_offs: -index * 3 - 1,
                y_offs: index * 5 + 2,
                colours,
                data: std::ptr::null_mut(),
            }; 6],
        );
        let pixels = zoom_levels()
            .map(|zoom| {
                let sprite = &mut sprites[zoom];
                sprite.width = scaled(width, zoom);
                sprite.height = scaled(height, zoom);
                let row = usize::from(sprite.width);
                let mut data: Vec<_> = (0..row * usize::from(sprite.height))
                    .map(|i| make_pixel(shape, &mut input, i % row))
                    .collect();
                sprite.data = data.as_mut_ptr();
                data
            })
            .collect();
        Self {
            _pixels: pixels,
            sprites,
        }
    }
}

/// An encoded sprite in zeroed memory, as the sprite cache allocates it.
#[derive(Default)]
struct Encoded {
    memory: Vec<u64>,
    size: usize,
}
#[expect(unsafe_code, reason = "an allocator, and a view of its memory")]
impl Encoded {
    fn new(blitter: &dyn Blitter, sprite_type: SpriteType, collection: &Collection) -> Self {
        extern "C" fn allocate(context: *mut c_void, size: usize) -> *mut c_void {
            // SAFETY: The context below, which nothing else uses during the call.
            let encoded = unsafe { &mut *context.cast::<Encoded>() };
            encoded.memory = vec![0; size / 8 + 1];
            encoded.size = size;
            encoded.memory.as_mut_ptr().cast()
        }
        let mut encoded = Self::default();
        let mut allocator = SpriteAllocator {
            context: (&raw mut encoded).cast(),
            allocate,
        };
        let sprite = blitter.encode(sprite_type, &collection.sprites, &mut allocator);
        assert!(std::ptr::eq(sprite.cast(), encoded.memory.as_ptr()));
        encoded
    }
    fn header(&self) -> &Sprite {
        // SAFETY: `encode` wrote the header at the start of the memory.
        unsafe { &*self.memory.as_ptr().cast() }
    }
    fn data(&self) -> &[u8] {
        // SAFETY: The memory is initialized and longer than `size`.
        let bytes = unsafe { std::slice::from_raw_parts(self.memory.as_ptr().cast(), self.size) };
        &bytes[size_of::<Sprite>()..]
    }
}

/// The ported blitters, in the order of the capture.
const PORTED: [BlitterKind; 3] = [
    BlitterKind::NULL,
    BlitterKind::BPP8_SIMPLE,
    BlitterKind::BPP8_OPTIMIZED,
];

#[test]
fn encoded_sprites_are_the_originals() {
    let _guard = fixture();
    let oracle = oracle::parse(ORACLE);
    let cases = [
        (SpriteType::Font, ZoomLevel::MIN, ZoomLevel::MAX),
        (SpriteType::Normal, ZoomLevel::MIN, ZoomLevel::MAX),
        (SpriteType::Normal, ZoomLevel::IN_2X, ZoomLevel::OUT_2X),
        (SpriteType::Normal, ZoomLevel::NORMAL, ZoomLevel::NORMAL),
    ];
    for kind in PORTED {
        let blitter = kind.blitter().unwrap();
        let rows = SPRITES.iter().enumerate().map(|(index, (name, ..))| {
            let collection = Collection::new(index);
            let mut row = String::from(*name);
            for (sprite_type, min, max) in cases {
                set_zoom_range(min, max);
                let encoded = Encoded::new(blitter, sprite_type, &collection);
                let sprite = encoded.header();
                let mut digest = Digest::new();
                digest.number(sprite.height.into());
                digest.number(sprite.width.into());
                digest.number(sprite.x_offs.into());
                digest.number(sprite.y_offs.into());
                digest.bytes(encoded.data());
                let _ = write!(row, " {}:{}", encoded.size, digest.text());
            }
            (format!("{} {name}", kind.name()), row)
        });
        oracle::check(&oracle, &format!("encode-{}", kind.name()), rows);
    }
}

const MODES: [(&str, BlitterMode); 6] = [
    ("normal", BlitterMode::Normal),
    ("colour", BlitterMode::ColourRemap),
    ("transparent", BlitterMode::Transparent),
    ("transparent-remap", BlitterMode::TransparentRemap),
    ("crash", BlitterMode::CrashRemap),
    ("black", BlitterMode::BlackRemap),
];

/// The screens after a sprite is drawn in one mode and zoom level: without a clip, then with one
/// at the left, the top, the right, and all sides. Each screen starts with random pixels and has
/// a border around the sprite.
fn draw(
    blitter: &dyn Blitter,
    encoded: &Encoded,
    sprite: &spriteloader::Sprite,
    (mode, zoom): (BlitterMode, ZoomLevel),
) -> Digest {
    let remap: [u8; 256] = std::array::from_fn(|i| (i * 73 + 41).to_le_bytes()[0]);
    let bytes = usize::from(blitter.screen_depth() / 8);
    let (width, height) = (i32::from(sprite.width), i32::from(sprite.height));
    let mut digest = Digest::new();
    for sides in [0u8, 1, 2, 4, 15] {
        let clip = |side: u8, size: i32, most: i32| {
            if sides & side != 0 {
                most.min((size - 1) / 2)
            } else {
                0
            }
        };
        let (left, right) = (clip(1, width, 3), clip(4, width, 3));
        let (top, bottom) = (clip(2, height, 2), clip(8, height, 2));
        let pitch = width + 11;
        let seed = u32::from(mode.to_underlying()) * 64 + u32::from(sides) + 7;
        let pixels = usize::try_from(pitch * (height + 4)).unwrap();
        let mut screen = Input::new(seed).bytes(pixels * bytes);
        let bp = BlitterParams {
            sprite: encoded.data().as_ptr().cast(),
            remap: match mode {
                BlitterMode::Normal | BlitterMode::BlackRemap => std::ptr::null(),
                _ => remap.as_ptr(),
            },
            skip_left: left,
            skip_top: top,
            width: width - left - right,
            height: height - top - bottom,
            sprite_width: encoded.header().width.into(),
            sprite_height: encoded.header().height.into(),
            left: 5 + left,
            top: 2 + top,
            dst: screen.as_mut_ptr().cast(),
            pitch,
        };
        blitter.draw(&bp, mode, zoom);
        digest.bytes(&screen);
    }
    digest
}

#[test]
fn drawn_sprites_are_the_originals() {
    let _guard = fixture();
    set_zoom_range(ZoomLevel::MIN, ZoomLevel::MAX);
    let oracle = oracle::parse(ORACLE);
    for kind in PORTED.into_iter().filter(|&kind| kind != BlitterKind::NULL) {
        let blitter = kind.blitter().unwrap();
        let rows = SPRITES.iter().enumerate().flat_map(|(index, (name, ..))| {
            let collection = Collection::new(index);
            let encoded = Encoded::new(blitter, SpriteType::Normal, &collection);
            MODES.map(|(mode_name, mode)| {
                let mut row = format!("{name} {mode_name}");
                for zoom in zoom_levels() {
                    let sprite = &collection.sprites[zoom];
                    let digest = draw(blitter, &encoded, sprite, (mode, zoom));
                    let _ = write!(row, " {}", digest.text());
                }
                (format!("{} {name} {mode_name}", kind.name()), row)
            })
        });
        oracle::check(&oracle, &format!("draw-{}", kind.name()), rows);
    }
}

/// Pixels from row to row of the screen of the other calls, of which 40 are visible.
const PITCH: i32 = 48;

/// The screen of the other calls, 30 rows of random pixels.
struct Screen {
    pixels: Vec<u8>,
    bytes: i32,
}
impl Screen {
    fn new(blitter: &dyn Blitter, seed: i32) -> Self {
        let bytes = i32::from(blitter.screen_depth() / 8).max(1);
        let size = usize::try_from(PITCH * 30 * bytes).unwrap();
        let seed = u32::try_from(seed).unwrap();
        Self {
            pixels: Input::new(seed).bytes(size),
            bytes,
        }
    }
    fn at(&mut self, x: i32, y: i32) -> *mut c_void {
        let offset = usize::try_from((x + y * PITCH) * self.bytes).unwrap();
        self.pixels.as_mut_ptr().wrapping_add(offset).cast()
    }
}

const LINES: [[i32; 4]; 26] = [
    [5, 5, 30, 12],
    [30, 12, 5, 5],
    [5, 20, 30, 9],
    [30, 9, 5, 20],
    [10, 3, 17, 27],
    [17, 27, 10, 3],
    [17, 3, 10, 27],
    [10, 27, 17, 3],
    [4, 8, 33, 8],
    [33, 8, 4, 8],
    [9, 2, 9, 25],
    [9, 25, 9, 2],
    [6, 6, 20, 20],
    [20, 6, 6, 20],
    [12, 12, 12, 12],
    [-3, 4, -3, 4],
    [-25, -9, 60, 41],
    [60, 41, -25, -9],
    [-9, -70, 50, 90],
    [50, 90, -9, -70],
    [-20, 10, -4, 12],
    [41, 3, 90, 9],
    [3, -40, 9, -2],
    [8, 31, 9, 80],
    [-1000, 5, 1000, 25],
    [7, -2000, 25, 1500],
];

/// The output of each call, after the call's name.
struct Calls {
    blitter: &'static dyn Blitter,
    rows: Vec<String>,
}
impl Calls {
    fn push(&mut self, name: &str, bytes: &[u8]) {
        let mut digest = Digest::new();
        digest.bytes(bytes);
        self.rows.push(format!("{name} {}", digest.text()));
    }

    fn properties(&mut self, kind: BlitterKind) {
        let blitter = self.blitter;
        self.rows.push(format!(
            "traits {} {} {} {} {} {}",
            blitter.screen_depth(),
            u8::from(blitter.is_32bpp_supported()),
            blitter.use_palette_animation().0,
            u8::from(blitter.needs_animation_buffer()),
            blitter.sprite_alignment(),
            kind.name()
        ));
        self.rows.push(format!(
            "sizes {} {} {}",
            blitter.buffer_size(0, 9),
            blitter.buffer_size(13, 7),
            blitter.buffer_size(65535, 65537)
        ));
        let mut row = String::from("move-to");
        for (x, y) in [(0, 0), (3, 4), (-2, 5), (7, -1)] {
            let video = Screen::new(blitter, 1).at(20, 10);
            let at = blitter.move_to(video, x, y);
            if at.is_null() {
                row.push_str(" null");
            } else {
                let moved = at.addr().wrapping_sub(video.addr()).cast_signed();
                let _ = write!(row, " {moved}");
            }
        }
        self.rows.push(row);
    }

    fn lines(&mut self) {
        for (i, [x, y, x2, y2]) in (0i32..).zip(LINES) {
            let mut pixels = Vec::new();
            for width in [1, 2, 3, 5, 8] {
                for dash in [0, 1, 3, 5] {
                    let mut screen = Screen::new(self.blitter, i * 32 + width);
                    self.blitter.draw_line(&Line {
                        video: screen.at(0, 0),
                        x,
                        y,
                        x2,
                        y2,
                        screen_width: 40,
                        screen_height: 30,
                        width,
                        dash,
                        colour: u8::try_from(i * 9 + width).unwrap(),
                    });
                    pixels.append(&mut screen.pixels);
                }
            }
            self.push(&format!("line-{i}"), &pixels);
        }
    }

    fn rectangles(&mut self) {
        for (width, height) in [(1, 1), (7, 3), (33, 1), (2, 19)] {
            let mut screen = Screen::new(self.blitter, width);
            let colour = PixelColour { p: 0xB7 };
            self.blitter
                .draw_rect(screen.at(4, 5), width, height, colour);
            self.push(&format!("rect-{width}x{height}"), &screen.pixels);
            for pal in [802, 803, 775] {
                let mut screen = Screen::new(self.blitter, pal);
                let palette = PaletteID::try_from(pal).unwrap();
                self.blitter
                    .draw_colour_mapping_rect(screen.at(4, 5), width, height, palette);
                self.push(&format!("mapping-{width}x{height}-{pal}"), &screen.pixels);
            }
        }
        let mut screen = Screen::new(self.blitter, 77);
        for (i, p) in (0..25).zip((0u16..).step_by(11)) {
            let colour = PixelColour {
                p: p.to_le_bytes()[0],
            };
            self.blitter.set_pixel(screen.at(2, 1), i + 3, i, colour);
        }
        self.push("pixels", &screen.pixels);
    }

    fn copies(&mut self) {
        for (width, height) in [(1, 4), (3, 5), (8, 1), (13, 9), (0, 3), (5, 0)] {
            let size = format!("{width}x{height}");
            let mut screen = Screen::new(self.blitter, width + 90);
            let mut buffer = vec![0x5A; 1024];
            let data = buffer.as_mut_ptr().cast();
            self.blitter
                .copy_to_buffer(screen.at(6, 7), data, width, height);
            self.push(&format!("copy-to-{size}"), &buffer);
            self.blitter
                .copy_from_buffer(screen.at(11, 9), buffer.as_ptr().cast(), width, height);
            self.push(&format!("copy-from-{size}"), &screen.pixels);
            buffer.fill(0xA5);
            let data = buffer.as_mut_ptr().cast();
            self.blitter
                .copy_image_to_buffer(screen.at(6, 7), data, width, height, 60);
            self.push(&format!("copy-image-{size}"), &buffer);
        }
    }

    fn scrolls(&mut self) {
        for scroll_y in [-4, 0, 5] {
            for scroll_x in [-7, 0, 6] {
                let mut screen = Screen::new(self.blitter, 200);
                let mut area = ScrollArea {
                    left: 3,
                    top: 2,
                    width: 30,
                    height: 21,
                };
                self.blitter
                    .scroll_buffer(screen.at(0, 0), &mut area, scroll_x, scroll_y);
                let ScrollArea {
                    left,
                    top,
                    width,
                    height,
                } = area;
                let name = format!("scroll:{scroll_x}:{scroll_y} {left} {top} {width} {height}");
                self.push(&name, &screen.pixels);
            }
        }
    }
}

#[test]
fn the_other_calls_leave_the_originals_pixels() {
    let _guard = fixture();
    let oracle = oracle::parse(ORACLE);
    let palette = Palette {
        palette: [Colour::default(); 256],
        first_dirty: 0,
        count_dirty: 0,
    };
    for kind in PORTED {
        let blitter = kind.blitter().unwrap();
        let mut calls = Calls {
            blitter,
            rows: Vec::new(),
        };
        calls.properties(kind);
        calls.lines();
        calls.rectangles();
        calls.copies();
        calls.scrolls();
        let screen = Screen::new(blitter, 300);
        blitter.palette_animate(&palette);
        calls.push("palette-animate", &screen.pixels);
        let rows = calls.rows.into_iter().map(|row| (row.clone(), row));
        oracle::check(&oracle, &format!("call-{}", kind.name()), rows);
    }
}

extern "C" fn anim_buffer() -> u8 {
    1
}
extern "C" fn no_anim_buffer() -> u8 {
    0
}

/// A build with every blitter.
const EVERYTHING: Services = Services {
    has_anim_buffer: anim_buffer,
    with_opengl: true,
    with_sse: true,
    ..Services::TEST_TABLE
};

fn names(services: &Services) -> Vec<&'static str> {
    BlitterKind::registered(services)
        .map(BlitterKind::name)
        .collect()
}

#[test]
fn each_build_registers_its_own_blitters() {
    let plain = [
        "32bpp-anim",
        "32bpp-optimized",
        "32bpp-simple",
        "8bpp-optimized",
        "8bpp-simple",
        "null",
    ];
    assert_eq!(names(&Services::TEST_TABLE), plain);
    let dedicated = Services {
        with_dedicated: true,
        ..EVERYTHING
    };
    assert_eq!(names(&dedicated), ["null"]);

    let mut expected = plain.to_vec();
    expected.push("40bpp-anim");
    for (usable, name) in [
        (cpu::has_sse2(), "32bpp-sse2"),
        (cpu::has_sse2(), "32bpp-sse2-anim"),
        (cpu::has_ssse3(), "32bpp-ssse3"),
        (cpu::has_sse4_1(), "32bpp-sse4"),
        (cpu::has_sse4_1(), "32bpp-sse4-anim"),
    ] {
        if usable {
            expected.push(name);
        }
    }
    // The original keeps its factories in a map by name.
    expected.sort_unstable();
    assert_eq!(names(&EVERYTHING), expected);
}

#[test]
fn a_blitter_is_found_by_its_name_in_any_case() {
    let cocoa = Services {
        with_cocoa: true,
        ..EVERYTHING
    };
    let dedicated = Services {
        with_dedicated: true,
        ..EVERYTHING
    };
    let hidden = Services {
        has_anim_buffer: no_anim_buffer,
        ..EVERYTHING
    };
    for (services, name, kind) in [
        (&EVERYTHING, "", Some(BlitterKind::BPP8_OPTIMIZED)),
        (&cocoa, "", Some(BlitterKind::BPP32_ANIM)),
        (&dedicated, "", Some(BlitterKind::NULL)),
        (&EVERYTHING, "8BPP-Simple", Some(BlitterKind::BPP8_SIMPLE)),
        (&EVERYTHING, "8bpp", None),
        (&EVERYTHING, "null ", None),
        (&dedicated, "8bpp-simple", None),
        (&EVERYTHING, "40bpp-anim", Some(BlitterKind::BPP40_ANIM)),
        (&hidden, "40bpp-anim", None),
    ] {
        let found = get_blitter_factory(services, name.as_bytes());
        assert_eq!(found, kind, "{name:?}");
    }
    // The help still lists what the driver in use refuses.
    assert!(names(&hidden).contains(&"40bpp-anim"));
}

#[test]
fn only_a_found_blitter_becomes_the_current_one() {
    let _guard = LOCK.lock();
    let selected = select_blitter(&EVERYTHING, b"8bpp-simple");
    assert_eq!(selected, Some(BlitterKind::BPP8_SIMPLE));
    assert_eq!(get_current_blitter(), selected);
    assert_eq!(select_blitter(&EVERYTHING, b"9bpp"), None);
    assert_eq!(get_current_blitter(), selected);
}

#[test]
fn the_help_aligns_the_names_at_the_right() {
    let info = get_blitters_info(&Services::TEST_TABLE);
    let expected = "List of blitters:
        32bpp-anim: 32bpp Animation Blitter (palette animation)
   32bpp-optimized: 32bpp Optimized Blitter (no palette animation)
      32bpp-simple: 32bpp Simple Blitter (no palette animation)
    8bpp-optimized: 8bpp Optimized Blitter (compression + all-ZoomLevel cache)
       8bpp-simple: 8bpp Simple Blitter (relative slow, but never wrong)
              null: Null Blitter (does nothing)

";
    assert_eq!(info, expected);
}
