/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The registry's rules, and every blitter against the original's pixels and encoded
//! sprites (`oracle.txt`). The inputs are those of `tools/oracle-recipes/blitters.patch`, in the
//! same order.

use super::*;
use crate::game_state::GameState;
use crate::gfx_func::screen::replace_screen_disable_anim;
use crate::gfx_type::{DrawPixelInfo, PALETTE_ANIM_SIZE, PALETTE_ANIM_START};
use crate::landscape_type::LandscapeType;
use crate::oracle;
use crate::settings_type::settings_game;
use crate::spriteloader::{self, CommonPixel, SpriteCollMap, SpriteComponent, SpriteComponents};
use crate::zoom_func::un_scale_by_zoom;
use std::collections::HashMap;

pub(crate) const ORACLE: &str = include_str!("oracle.txt");

/// The screen of the capture.
const SCREEN: DrawPixelInfo = DrawPixelInfo {
    dst_ptr: std::ptr::null_mut(),
    left: 0,
    top: 0,
    width: 40,
    height: 30,
    pitch: PITCH,
    zoom: ZoomLevel::Min,
};
/// The animation buffer of the video driver, which has none while this is empty.
static ANIM: GameState<Vec<u8>> = GameState::new(Vec::new());
/// The areas that the blitter asked the driver to redraw.
static DIRTY: GameState<String> = GameState::new(String::new());

/// A test video driver that exposes [`ANIM`] and records [`DIRTY`].
struct AnimDriver {
    has_anim: bool,
}
impl crate::video_driver::VideoDriver for AnimDriver {
    fn start(&self, _parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        Ok(())
    }
    fn stop(&self) {}
    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        let _ = write!(native::dirty(), " {left}:{top}:{width}:{height}");
    }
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
        "test-anim"
    }
    fn has_anim_buffer(&self) -> bool {
        self.has_anim
    }
    fn get_anim_buffer(&self) -> *mut u8 {
        match native::anim() {
            anim if anim.is_empty() => std::ptr::null_mut(),
            anim => anim.as_mut_ptr(),
        }
    }
}

static DRIVER_WITH_ANIM: AnimDriver = AnimDriver { has_anim: true };
static DRIVER_WITHOUT_ANIM: AnimDriver = AnimDriver { has_anim: false };

/// Put the recolour sprite of a palette in the sprite cache: 256 colours after the first byte.
fn load_recolour_sprite(sprite: PaletteID) {
    let mut table = [0; 257];
    for (i, entry) in (0u32..).zip(&mut table[1..]) {
        *entry = low_byte(i.wrapping_mul(37).wrapping_add(sprite));
    }
    crate::spritecache::testing::set_sprite(sprite, SpriteType::Recolour, 1, &table);
}

/// The stand-ins of the state outside the blitters. Each test has a process of its own, and no
/// reference to one outlives the statement that asks for it.
mod native {
    use super::{ANIM, DIRTY, DrawPixelInfo, Palette, screen_address};

    #[expect(unsafe_code, reason = "one test at a time uses the static")]
    pub(super) fn anim() -> &'static mut Vec<u8> {
        // SAFETY: The module's contract.
        unsafe { &mut *ANIM.get() }
    }
    #[expect(unsafe_code, reason = "one test at a time uses the static")]
    pub(super) fn cur_palette() -> &'static mut Palette {
        // SAFETY: The module's contract.
        unsafe { &mut *crate::palette::cur_palette() }
    }
    #[expect(unsafe_code, reason = "one test at a time uses the static")]
    pub(super) fn dirty() -> &'static mut String {
        // SAFETY: The module's contract.
        unsafe { &mut *DIRTY.get() }
    }
    #[expect(unsafe_code, reason = "one test at a time uses the static")]
    pub(super) fn screen() -> &'static mut DrawPixelInfo {
        // SAFETY: The module's contract.
        unsafe { &mut *screen_address() }
    }
}

/// Install the test video driver, load the recolour sprites and set the current palette. That is
/// not the fixed palette, in which a colour is looked up by its nearest index.
fn bind_table() {
    crate::driver::testing::set_video_driver(&DRIVER_WITH_ANIM);
    *native::screen() = SCREEN;
    MAPPINGS.into_iter().for_each(load_recolour_sprite);
    set_colours(native::cur_palette(), &mut Input::new(4242));
}

/// The palettes that the capture draws a colour mapping with.
const MAPPINGS: [PaletteID; 3] = [802, 803, 775];

/// Install the test video driver, set the game's `landscape`, and select a blitter whose palette
/// the video backend animates.
pub(crate) fn select_animated(landscape: LandscapeType) {
    settings_game().game_creation.landscape.set(landscape);
    crate::driver::testing::set_video_driver(&DRIVER_WITH_ANIM);
    assert_eq!(
        select_blitter_with(EVERYTHING, b"8bpp-optimized"),
        Some(BlitterKind::BPP8_OPTIMIZED)
    );
}

/// Give a palette new colours.
fn set_colours(palette: &mut Palette, colours: &mut Input) {
    for colour in &mut palette.palette[1..] {
        *colour = Colour::from_data(colours.next() | 0xFF00_0000);
    }
}

/// A palette that a blitter with an animation buffer gets.
fn new_palette() -> Palette {
    let mut palette = Palette {
        palette: [Colour::default(); 256],
        first_dirty: PALETTE_ANIM_START.into(),
        count_dirty: PALETTE_ANIM_SIZE.into(),
    };
    set_colours(&mut palette, &mut Input::new(5151));
    palette
}

/// The state of the output that the capture observes a blitter with an animation buffer in; the
/// others do not read it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Driver {
    /// It has an animation buffer, if the blitter needs one.
    Ready,
    /// It has one, and the output is a giant screenshot.
    Disabled,
    /// It has no animation buffer.
    Bare,
}

/// A ported blitter in one state of the driver, by its name in the capture.
#[derive(Clone, Copy)]
struct Case {
    kind: BlitterKind,
    driver: Driver,
    name: &'static str,
    blitter: &'static dyn Blitter,
}

impl Case {
    fn new(kind: BlitterKind, driver: Driver) -> Self {
        Self {
            kind,
            driver,
            name: match driver {
                Driver::Ready => kind.name(),
                Driver::Disabled if kind == BlitterKind::BPP32_ANIM => "32bpp-anim:disabled",
                Driver::Disabled if kind == BlitterKind::BPP32_SSE2_ANIM => {
                    "32bpp-sse2-anim:disabled"
                }
                Driver::Disabled if kind == BlitterKind::BPP32_SSE4_ANIM => {
                    "32bpp-sse4-anim:disabled"
                }
                Driver::Disabled => "40bpp-anim:disabled",
                Driver::Bare => "40bpp-anim:bare",
            },
            blitter: kind.blitter().unwrap(),
        }
    }

    /// Whether the blitter has an animation buffer of its own.
    fn has_own_anim(self) -> bool {
        OWN_ANIM.contains(&self.kind)
    }

    /// Start a new screen: its animation buffer, in which about half of the pixels have no index,
    /// or that of the blitter.
    fn start_screen(self, pixels: &mut [u8], (width, height, pitch): (i32, i32, i32), seed: u32) {
        let screen = native::screen();
        screen.dst_ptr = pixels.as_mut_ptr().cast();
        (screen.width, screen.height, screen.pitch) = (width, height, pitch);
        let has_anim = self.blitter.needs_animation_buffer() && self.driver != Driver::Bare;
        let count = pixels.len() / size_of::<Colour>();
        let mut input = Input::new(seed + 1000);
        if self.has_own_anim() {
            replace_screen_disable_anim(false);
            self.blitter.post_resize();
            // This also recolours the screen.
            let buffer = input.bytes(self.screen_size());
            let video = pixels.as_mut_ptr().cast();
            self.blitter
                .copy_from_buffer(video, buffer.as_ptr().cast(), width, height);
        } else {
            *native::anim() = std::iter::repeat_with(|| match input.next() {
                value if value & 0x0010_0000 == 0 => 0,
                value => low_byte(value >> 11),
            })
            .take(if has_anim { count } else { 0 })
            .collect();
        }
        replace_screen_disable_anim(self.driver == Driver::Disabled);
    }

    /// The bytes of a buffer for the whole screen.
    fn screen_size(self) -> usize {
        let screen = native::screen();
        self.blitter
            .buffer_size(screen.width.unsigned_abs(), screen.height.unsigned_abs())
    }

    /// The driver's animation buffer, or the visible pixels and what the blitter's own has for
    /// them.
    fn anim(self) -> Vec<u8> {
        if !self.has_own_anim() {
            return native::anim().clone();
        }
        let DrawPixelInfo {
            dst_ptr,
            width,
            height,
            ..
        } = *native::screen();
        let mut buffer = vec![0; self.screen_size()];
        replace_screen_disable_anim(false);
        self.blitter
            .copy_to_buffer(dst_ptr, buffer.as_mut_ptr().cast(), width, height);
        replace_screen_disable_anim(self.driver == Driver::Disabled);
        buffer
    }

    /// The names and places in [`SPRITES`] of the sprites that the capture gives the blitter. The
    /// SSE encoder counts the bytes of a line in 16 bits, so "widest" is its longest. The sprites
    /// from there on are for the blitters that draw a sprite by its flags, and the anim ones beside
    /// them.
    fn sprites(self) -> impl Iterator<Item = (usize, &'static str)> {
        let has_flags = self.has_own_anim()
            || [
                BlitterKind::BPP32_SSE2,
                BlitterKind::BPP32_SSSE3,
                BlitterKind::BPP32_SSE4,
            ]
            .contains(&self.kind);
        let names = SPRITES.iter().map(|(name, ..)| *name).enumerate();
        names.filter(move |(index, name)| match *name {
            "longest" => !has_flags,
            _ => has_flags || *index < 17,
        })
    }
}

/// The blitters with an animation buffer of their own.
const OWN_ANIM: [BlitterKind; 3] = [
    BlitterKind::BPP32_ANIM,
    BlitterKind::BPP32_SSE2_ANIM,
    BlitterKind::BPP32_SSE4_ANIM,
];

/// Before its first resize a blitter has no animation buffer, and leaves the caller's alone.
fn assert_copies_nothing_before_a_resize(blitter: &dyn Blitter) {
    let (mut pixels, mut buffer) = ([1u8; 4], [0x5Au8; 6]);
    let video = pixels.as_mut_ptr().cast::<c_void>();
    native::screen().dst_ptr = video;
    replace_screen_disable_anim(false);
    blitter.copy_to_buffer(video, buffer.as_mut_ptr().cast(), 1, 1);
    assert_eq!(buffer, [0x5A; 6]);
}

/// Select each blitter with an animation buffer of its own, and call `observe` with it and with
/// the case of a giant screenshot. The palette when the blitter is made stays its own, whatever
/// the current one becomes.
fn for_each_own_anim(mut observe: impl FnMut(Case, Case)) {
    let current = native::cur_palette().clone();
    let mut own = Input::new(4343);
    for kind in OWN_ANIM {
        set_colours(native::cur_palette(), &mut own);
        let selected = select_blitter_with(EVERYTHING, kind.name().as_bytes());
        assert_eq!(selected, Some(kind));
        native::cur_palette().clone_from(&current);
        assert_copies_nothing_before_a_resize(kind.blitter().unwrap());
        observe(
            Case::new(kind, Driver::Ready),
            Case::new(kind, Driver::Disabled),
        );
    }
}

/// Every blitter without an animation buffer of its own, in the order of the capture.
fn cases_without_own_anim() -> impl Iterator<Item = Case> {
    WITHOUT_OWN_ANIM
        .map(|kind| Case::new(kind, Driver::Ready))
        .into_iter()
}

/// `40bpp-anim` when it does not animate.
fn without_animation() -> [Case; 2] {
    [Driver::Disabled, Driver::Bare].map(|driver| Case::new(BlitterKind::BPP40_ANIM, driver))
}

fn set_zoom_range(min: ZoomLevel, max: ZoomLevel) {
    let gui = &crate::settings_type::settings_client().gui;
    gui.zoom_min.set(min);
    gui.zoom_max.set(max);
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
    Still,
    StillMixed,
    Plain,
}
use Shape::{Clear, Mixed, Opaque, Plain, Remap, Runs, Still, StillMixed};

const SPRITES: [(&str, Shape, u16, u16); 21] = [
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
    ("widest", Runs, 16381, 1),
    ("still", Still, 33, 9),
    ("still-mixed", StillMixed, 33, 9),
    ("plain", Plain, 33, 9),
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
        // No pixel of these is palette animated, and none of the last one is remapped.
        Still => {
            p.m = p.m % 226 + 1;
            if kind & 0xC00 == 0 {
                p = CommonPixel::default();
            }
        }
        StillMixed => {
            p.m = p.m % 226 + 1;
            if kind & 0x300 == 0 {
                p.a = low_byte(kind);
            }
            if p.a == 0 {
                p = CommonPixel::default();
            }
        }
        Plain => {
            p.m = 0;
            if kind & 0x300 == 0 {
                p.a = low_byte(kind);
            }
        }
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
    ZoomLevel::range_inclusive(ZoomLevel::Min, ZoomLevel::Max)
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

/// The blitters without an animation buffer of their own, in the order of the capture.
const WITHOUT_OWN_ANIM: [BlitterKind; 9] = [
    BlitterKind::NULL,
    BlitterKind::BPP8_SIMPLE,
    BlitterKind::BPP8_OPTIMIZED,
    BlitterKind::BPP32_SIMPLE,
    BlitterKind::BPP32_OPTIMIZED,
    BlitterKind::BPP40_ANIM,
    BlitterKind::BPP32_SSE2,
    BlitterKind::BPP32_SSSE3,
    BlitterKind::BPP32_SSE4,
];

#[test]
fn encoded_sprites_are_the_originals() {
    bind_table();
    let oracle = oracle::parse(ORACLE);
    let cases = [
        (SpriteType::Font, ZoomLevel::Min, ZoomLevel::Max),
        (SpriteType::Normal, ZoomLevel::Min, ZoomLevel::Max),
        (SpriteType::Normal, ZoomLevel::In2x, ZoomLevel::Out2x),
        (SpriteType::Normal, ZoomLevel::Normal, ZoomLevel::Normal),
    ];
    let check = |case: Case| {
        let (kind, blitter) = (case.kind, case.blitter);
        let rows = case.sprites().map(|(index, name)| {
            let collection = Collection::new(index);
            let mut row = String::from(name);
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
    };
    cases_without_own_anim().for_each(check);
    for_each_own_anim(|case, _| check(case));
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
    case: Case,
    encoded: &Encoded,
    sprite: &spriteloader::Sprite,
    (mode, zoom): (BlitterMode, ZoomLevel),
) -> Digest {
    let remap: [u8; 256] = std::array::from_fn(|i| (i * 73 + 41).to_le_bytes()[0]);
    let bytes = usize::from(case.blitter.screen_depth() / 8);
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
        case.start_screen(&mut screen, (pitch, height + 4, pitch), seed);
        // The destination starts inside the screen.
        let origin = usize::try_from(pitch + 2).unwrap() * bytes;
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
            left: 3 + left,
            top: 1 + top,
            dst: screen.as_mut_ptr().wrapping_add(origin).cast(),
            pitch,
        };
        case.blitter.draw(&bp, mode, zoom);
        digest.bytes(&screen);
        digest.bytes(&case.anim());
    }
    digest
}

#[test]
fn drawn_sprites_are_the_originals() {
    bind_table();
    set_zoom_range(ZoomLevel::Min, ZoomLevel::Max);
    let oracle = oracle::parse(ORACLE);
    let check = |case: Case| {
        // A driver without a buffer and a giant screenshot leave the drawing to the parent class.
        let sprites = match case.driver {
            Driver::Bare => 3,
            Driver::Disabled if case.has_own_anim() => 3,
            _ => SPRITES.len(),
        };
        let rows = case.sprites().take(sprites).flat_map(|(index, name)| {
            let collection = Collection::new(index);
            let encoded = Encoded::new(case.blitter, SpriteType::Normal, &collection);
            MODES.map(|(mode_name, mode)| {
                let mut row = format!("{name} {mode_name}");
                for zoom in zoom_levels() {
                    let sprite = &collection.sprites[zoom];
                    let digest = draw(case, &encoded, sprite, (mode, zoom));
                    let _ = write!(row, " {}", digest.text());
                }
                (format!("{} {name} {mode_name}", case.name), row)
            })
        });
        oracle::check(&oracle, &format!("draw-{}", case.name), rows);
    };
    let cases = cases_without_own_anim().filter(|case| case.kind != BlitterKind::NULL);
    cases.chain(without_animation()).for_each(check);
    for_each_own_anim(|case, disabled| {
        check(case);
        // The capture made its other calls before.
        let _screen = Screen::new(case, 0);
        case.blitter.palette_animate(&new_palette());
        check(disabled);
    });
}

/// Pixels from row to row of the screen of the other calls, of which 40 are visible.
const PITCH: i32 = 48;

/// The screen of the other calls, 30 rows of random pixels.
struct Screen {
    case: Case,
    pixels: Vec<u8>,
    bytes: i32,
}
impl Screen {
    fn new(case: Case, seed: i32) -> Self {
        let bytes = i32::from(case.blitter.screen_depth() / 8).max(1);
        let count = usize::try_from(PITCH * 30).unwrap();
        let seed = u32::try_from(seed).unwrap();
        let mut pixels = Input::new(seed).bytes(count * usize::try_from(bytes).unwrap());
        case.start_screen(&mut pixels, (40, 30, PITCH), seed);
        Self {
            case,
            pixels,
            bytes,
        }
    }
    /// What a call left: the screen, and the animation buffer if there is one.
    fn left(&self) -> Vec<u8> {
        [self.pixels.as_slice(), &self.case.anim()].concat()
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
    case: Case,
    blitter: &'static dyn Blitter,
    rows: Vec<String>,
}
impl Calls {
    fn new(case: Case) -> Self {
        Self {
            case,
            blitter: case.blitter,
            rows: Vec::new(),
        }
    }

    /// Compare the calls so far with the capture.
    fn check(self, oracle: &HashMap<&str, oracle::Section<'_>>) {
        let rows = self.rows.into_iter().map(|row| (row.clone(), row));
        oracle::check(oracle, &format!("call-{}", self.case.name), rows);
    }

    fn push(&mut self, name: &str, bytes: &[u8]) {
        let mut digest = Digest::new();
        digest.bytes(bytes);
        self.rows.push(format!("{name} {}", digest.text()));
    }

    fn properties(&mut self) {
        let blitter = self.blitter;
        self.rows.push(format!(
            "traits {} {} {} {} {} {}",
            blitter.screen_depth(),
            u8::from(blitter.is_32bpp_supported()),
            blitter.use_palette_animation().0,
            u8::from(blitter.needs_animation_buffer()),
            blitter.sprite_alignment(),
            self.case.kind.name()
        ));
        self.rows.push(format!(
            "sizes {} {} {}",
            blitter.buffer_size(0, 9),
            blitter.buffer_size(13, 7),
            blitter.buffer_size(20000, 20000)
        ));
        let mut row = String::from("move-to");
        for (x, y) in [(0, 0), (3, 4), (-2, 5), (7, -1)] {
            let video = Screen::new(self.case, 1).at(20, 10);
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
                    let mut screen = Screen::new(self.case, i * 32 + width);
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
                    pixels.append(&mut screen.left());
                }
            }
            self.push(&format!("line-{i}"), &pixels);
        }
    }

    fn rectangles(&mut self) {
        for (width, height) in [(1, 1), (7, 3), (33, 1), (2, 19)] {
            let mut screen = Screen::new(self.case, width);
            let colour = PixelColour { p: 0xB7 };
            self.blitter
                .draw_rect(screen.at(4, 5), width, height, colour);
            self.push(&format!("rect-{width}x{height}"), &screen.left());
            for pal in MAPPINGS {
                let mut screen = Screen::new(self.case, pal.cast_signed());
                self.blitter
                    .draw_colour_mapping_rect(screen.at(4, 5), width, height, pal);
                self.push(&format!("mapping-{width}x{height}-{pal}"), &screen.left());
            }
        }
        let mut screen = Screen::new(self.case, 77);
        for (i, p) in (0..25).zip((0u16..).step_by(11)) {
            let colour = PixelColour {
                p: p.to_le_bytes()[0],
            };
            self.blitter.set_pixel(screen.at(2, 1), i + 3, i, colour);
        }
        self.push("pixels", &screen.left());
    }

    fn copies(&mut self) {
        for (width, height) in [(1, 4), (3, 5), (8, 1), (13, 9), (0, 3), (5, 0)] {
            let size = format!("{width}x{height}");
            let mut screen = Screen::new(self.case, width + 90);
            let depth = usize::from(self.blitter.screen_depth() / 8).max(1);
            let mut buffer = vec![0x5A; 1024 * depth];
            let data = buffer.as_mut_ptr().cast();
            self.blitter
                .copy_to_buffer(screen.at(6, 7), data, width, height);
            self.push(&format!("copy-to-{size}"), &buffer);
            self.blitter
                .copy_from_buffer(screen.at(11, 9), buffer.as_ptr().cast(), width, height);
            self.push(&format!("copy-from-{size}"), &screen.left());
            buffer.fill(0xA5);
            let data = buffer.as_mut_ptr().cast();
            self.blitter
                .copy_image_to_buffer(screen.at(6, 7), data, width, height, 60);
            self.push(&format!("copy-image-{size}"), &buffer);
        }
    }

    /// Every call that needs no special state.
    fn all(&mut self, fixed: &Palette) {
        self.properties();
        self.lines();
        self.rectangles();
        self.copies();
        self.scrolls();
        let screen = Screen::new(self.case, 300);
        self.blitter.palette_animate(fixed);
        self.blitter.post_resize();
        self.push("palette-animate", &screen.left());
    }

    /// The calls that show the palette and the animation buffer of a blitter that has its own.
    fn own_animation(&mut self) {
        let blitter = self.blitter;
        let palette = new_palette();
        let mut animate = |name: &str, prepare: &dyn Fn(&mut Screen)| {
            let mut screen = Screen::new(self.case, 301);
            prepare(&mut screen);
            native::dirty().clear();
            blitter.palette_animate(&palette);
            self.push(&format!("{name}{}", native::dirty()), &screen.left());
        };
        animate("animate-random", &|_| {});
        // Neighbours of one colour and the default brightness, at several distances from the
        // edges.
        animate("animate-plain", &|screen| {
            for (y, step) in (0..30).zip(0u8..) {
                let p = if y % 5 == 0 { 226 } else { 227 + step % 29 };
                blitter.draw_rect(screen.at(y % 9, y), 40 - y, 1, PixelColour { p });
            }
        });
        animate("animate-nothing", &|screen| {
            blitter.draw_rect(screen.at(0, 0), 40, 30, PixelColour { p: 5 });
        });

        // The new palette stays the blitter's own; a giant screenshot has the current one in some
        // calls.
        for (name, disable) in [("palette-own", false), ("palette-disabled", true)] {
            let mut screen = Screen::new(self.case, 302);
            replace_screen_disable_anim(disable);
            let colour = PixelColour { p: 99 };
            blitter.draw_rect(screen.at(1, 1), 5, 4, colour);
            blitter.set_pixel(screen.at(9, 1), 2, 3, colour);
            blitter.draw_line(&Line {
                video: screen.at(0, 0),
                x: 3,
                y: 9,
                x2: 30,
                y2: 20,
                screen_width: 40,
                screen_height: 30,
                width: 2,
                dash: 0,
                colour: colour.p,
            });
            self.push(name, &screen.left());
        }

        // A buffer as wide as the screen's rows survives when the size stays, and is wiped when
        // it changes.
        let mut screen = Screen::new(self.case, 303);
        for height in [30, 30, 29] {
            native::screen().width = 48;
            native::screen().height = height;
            blitter.post_resize();
            self.push(&format!("resize-{height}"), &screen.left());
            blitter.draw_rect(screen.at(7, 6), 9, 8, PixelColour { p: 230 });
        }
    }

    fn scrolls(&mut self) {
        for scroll_y in [-4, 0, 5] {
            for scroll_x in [-7, 0, 6] {
                let mut screen = Screen::new(self.case, 200);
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
                self.push(&name, &screen.left());
            }
        }
    }
}

#[test]
fn the_other_calls_leave_the_originals_pixels() {
    bind_table();
    let fixed = &crate::table::palettes::PALETTE;
    crate::debug::tests::take();
    let oracle = oracle::parse(ORACLE);
    for case in cases_without_own_anim() {
        let mut calls = Calls::new(case);
        calls.all(fixed);
        calls.check(&oracle);
    }

    let [disabled, bare] = without_animation();
    let mut calls = Calls::new(disabled);
    calls.lines();
    calls.rectangles();
    calls.check(&oracle);
    // The six other 32bpp classes say that they do not know palette 775, for each of four
    // rectangles.
    let message = "32bpp blitter doesn't know how to draw this colour table ('775')";
    let line = ("misc".to_owned(), 0, message.as_bytes().to_vec());
    assert_eq!(crate::debug::tests::take(), vec![line.clone(); 24]);
    // The other calls need the driver's buffer.
    let mut calls = Calls::new(bare);
    calls.copies();
    calls.check(&oracle);

    for_each_own_anim(|case, disabled| {
        let mut calls = Calls::new(case);
        calls.all(fixed);
        calls.own_animation();
        calls.check(&oracle);
        let mut calls = Calls::new(disabled);
        calls.lines();
        calls.rectangles();
        calls.check(&oracle);
        let loaded = (
            "driver".to_owned(),
            1,
            format!("Successfully loaded blitter '{}'", case.kind.name()).into_bytes(),
        );
        let mut expected = vec![loaded];
        expected.extend(std::iter::repeat_n(line.clone(), 8));
        assert_eq!(crate::debug::tests::take(), expected);
    });
}

/// A plain build with no optional blitters.
const PLAIN: BuildFeatures = BuildFeatures {
    with_dedicated: false,
    with_opengl: false,
    with_sse: false,
};

/// A build with every blitter.
const EVERYTHING: BuildFeatures = BuildFeatures {
    with_dedicated: false,
    with_opengl: true,
    with_sse: true,
};

fn names(build: BuildFeatures) -> Vec<&'static str> {
    BlitterKind::registered(build)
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
    assert_eq!(names(PLAIN), plain);
    let dedicated = BuildFeatures {
        with_dedicated: true,
        ..EVERYTHING
    };
    assert_eq!(names(dedicated), ["null"]);

    let mut expected = plain.to_vec();
    expected.push("40bpp-anim");
    for (usable, name) in [
        (crate::cpu::has_sse2(), "32bpp-sse2"),
        (crate::cpu::has_sse2(), "32bpp-sse2-anim"),
        (crate::cpu::has_ssse3(), "32bpp-ssse3"),
        (crate::cpu::has_sse4_1(), "32bpp-sse4"),
        (crate::cpu::has_sse4_1(), "32bpp-sse4-anim"),
    ] {
        if usable {
            expected.push(name);
        }
    }
    // The original keeps its factories in a map by name.
    expected.sort_unstable();
    assert_eq!(names(EVERYTHING), expected);
}

#[test]
fn a_blitter_is_found_by_its_name_in_any_case() {
    let dedicated = BuildFeatures {
        with_dedicated: true,
        ..EVERYTHING
    };
    for (has_anim, build, name, kind) in [
        (true, EVERYTHING, "", Some(BlitterKind::BPP8_OPTIMIZED)),
        (true, dedicated, "", Some(BlitterKind::NULL)),
        (
            true,
            EVERYTHING,
            "8BPP-Simple",
            Some(BlitterKind::BPP8_SIMPLE),
        ),
        (true, EVERYTHING, "8bpp", None),
        (true, EVERYTHING, "null ", None),
        (true, dedicated, "8bpp-simple", None),
        (
            true,
            EVERYTHING,
            "40bpp-anim",
            Some(BlitterKind::BPP40_ANIM),
        ),
        (false, EVERYTHING, "40bpp-anim", None),
    ] {
        let driver = if has_anim {
            &DRIVER_WITH_ANIM
        } else {
            &DRIVER_WITHOUT_ANIM
        };
        crate::driver::testing::set_video_driver(driver);
        let found = get_blitter_factory(build, name.as_bytes());
        assert_eq!(found, kind, "{name:?}");
    }
    // The help still lists what the driver in use refuses.
    assert!(names(EVERYTHING).contains(&"40bpp-anim"));
}

#[test]
fn only_a_found_blitter_becomes_the_current_one() {
    // The main thread selects, and the game thread sees it.
    bind_table();
    let selected = select_blitter_with(PLAIN, b"8bpp-simple");
    assert_eq!(selected, Some(BlitterKind::BPP8_SIMPLE));
    std::thread::spawn(move || {
        assert_eq!(get_current_blitter(), selected);
        assert_eq!(select_blitter_with(PLAIN, b"9bpp"), None);
    })
    .join()
    .unwrap();
    assert_eq!(get_current_blitter(), selected);
}

#[test]
fn the_help_aligns_the_names_at_the_right() {
    let info = get_blitters_info(PLAIN);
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
