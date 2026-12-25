/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The blitters (`blitter/base.hpp`) and the registry of all of them (`blitter/factory.hpp`).
//!
//! C++'s `Blitter` forwards to the blitters through the exports here.
//!
//! Contract: the native table is bound for the process before `main`, and the statics it points
//! at live as long. A call names only live memory: the rectangle or the pixels it draws lie in
//! the buffer it passes, whose rows are `_screen.pitch` pixels apart ([`BlitterParams::pitch`]
//! for a sprite). The sprite of a [`BlitterParams`] is the data that the same blitter's encoder
//! wrote, at a zoom level it encoded, and `remap` has 256 bytes in the modes that read it;
//! the other modes may pass null. `GfxBlitter` clips and asserts the rectangle, so nothing here
//! checks it again.
//!
//! The screen and the encoded sprites are reached through raw pointers alone. The video driver
//! and the windows hold the same screen memory, so no reference or slice is formed to it.
//! Drawing steps a pointer past the last pixel of a row before it tests the width, which is why
//! the steps are `wrapping_add`: the result is not read.
//!
//! Drawing and encoding hold the game-state mutex. `PaletteAnimate` does not: `VideoDriver::Tick`
//! calls it on the drawing thread after it released the mutex. So a blitter's own palette and
//! animation buffer belong to the drawing thread, and its encoder may not touch them.

mod bpp32_anim;
mod bpp32_base;
mod bpp32_optimized;
mod bpp32_simple;
mod bpp40_anim;
mod bpp8_base;
mod bpp8_optimized;
mod bpp8_simple;
mod common;
mod null;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod sse;

use crate::byte_strings::native_str_equals_ignore_case;
use crate::game_state::ServiceSlot;
use crate::gfx_type::{Colour, DrawPixelInfo, Palette, PaletteID, PixelColour, SpriteType};
use crate::raw_field::read_field;
use crate::services::ByteSpan;
use crate::settings_type::SettingAddresses;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU8, Ordering};

/// `BlitterMode`: the modes of blitting we can do.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlitterMode(u8);
crate::enum_type::impl_underlying!(BlitterMode, u8);
impl BlitterMode {
    /// Perform the simple blitting.
    pub const Normal: Self = Self(0);
    /// Perform a colour remapping.
    pub const ColourRemap: Self = Self(1);
    /// Perform transparency darkening remapping.
    pub const Transparent: Self = Self(2);
    /// Perform transparency colour remapping.
    pub const TransparentRemap: Self = Self(3);
    /// Perform a crash remapping.
    pub const CrashRemap: Self = Self(4);
    /// Perform remapping to a completely blackened sprite
    pub const BlackRemap: Self = Self(5);
}

/// `Blitter::PaletteAnimation`: types of palette animation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteAnimation(u8);
impl PaletteAnimation {
    /// No palette animation
    pub const None: Self = Self(0);
    /// Palette animation should be done by video backend (8bpp only!)
    pub const VideoBackend: Self = Self(1);
    /// The blitter takes care of the palette animation
    pub const Blitter: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `Blitter::BlitterParams`: parameters related to blitting.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDBlitterParams" ["blitter"] => pub struct BlitterParams {
        /// Pointer to the sprite how ever the encoder stored it
        pub sprite: *const c_void,
        /// XXX -- Temporary storage for remap array
        pub remap: *const u8,
        /// How much pixels of the source to skip on the left (based on zoom of dst)
        pub skip_left: i32,
        /// How much pixels of the source to skip on the top (based on zoom of dst)
        pub skip_top: i32,
        /// The width in pixels that needs to be drawn to dst
        pub width: i32,
        /// The height in pixels that needs to be drawn to dst
        pub height: i32,
        /// Real width of the sprite
        pub sprite_width: i32,
        /// Real height of the sprite
        pub sprite_height: i32,
        /// The offset in the 'dst' in pixels to start drawing
        pub left: i32,
        /// The offset in the 'dst' in pixels to start drawing
        pub top: i32,
        /// Destination buffer
        pub dst: *mut c_void,
        /// The pitch of the destination buffer
        pub pitch: i32,
    }
    /// The arguments of `Blitter::DrawLine`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDBlitterLine" ["blitter"] => pub struct Line {
        /// The destination pointer (video-buffer).
        pub video: *mut c_void,
        /// The x coordinate from where the line starts.
        pub x: i32,
        /// The y coordinate from where the line starts.
        pub y: i32,
        /// The x coordinate to where the line goes.
        pub x2: i32,
        /// The y coordinate to where the lines goes.
        pub y2: i32,
        /// The width of the screen you are drawing in (to avoid buffer-overflows).
        pub screen_width: i32,
        /// The height of the screen you are drawing in (to avoid buffer-overflows).
        pub screen_height: i32,
        /// Line width.
        pub width: i32,
        /// Length of dashes for dashed lines. 0 means solid line.
        pub dash: i32,
        /// A pixel colour.
        pub colour: u8,
    }
    /// The part of the screen that `Blitter::ScrollBuffer` scrolls, and on return the part that
    /// holds the scrolled image.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "OpenTTDBlitterScroll" ["blitter"] => pub struct ScrollArea {
        /// The left value of the screen to scroll.
        pub left: i32,
        /// The top value of the screen to scroll.
        pub top: i32,
        /// The width of the screen to scroll.
        pub width: i32,
        /// The height of the screen to scroll.
        pub height: i32,
    }
    /// What a blitter answers alike for as long as it lives. C++ keeps it beside the kind.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDBlitterTraits" ["blitter"] => pub struct Traits {
        /// `GetName`: the name of the blitter, a process-lifetime string of `name_size` bytes.
        pub name: *const u8,
        /// The length of `name`.
        pub name_size: usize,
        /// `GetScreenDepth`.
        pub screen_depth: u8,
        /// `UsePaletteAnimation`.
        pub palette_animation: PaletteAnimation,
        /// `NeedsAnimationBuffer`.
        pub needs_animation_buffer: bool,
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The state outside the blitters that they read, and what the registry needs to know of
    /// the build. The library is the same for every build, so C++ says what is in this one.
    "OpenTTDBlitterServices" ["blitter"] => pub struct Services {
        /// `_cur_palette`.
        pub cur_palette: *const Palette,
        /// `VideoDriver::GetInstance()->GetAnimBuffer()`: the driver's animation buffer, or null.
        pub get_anim_buffer: extern "C" fn() -> *mut u8,
        /// `GetNonSprite(sprite, type)`: the recolour sprite.
        pub get_non_sprite: extern "C" fn(PaletteID, SpriteType) -> *const u8,
        /// `VideoDriver::GetInstance()->HasAnimBuffer()`, and true when there is no driver.
        pub has_anim_buffer: extern "C" fn() -> u8,
        /// `VideoDriver::GetInstance()->MakeDirty(left, top, width, height)`.
        pub make_dirty: extern "C" fn(i32, i32, i32, i32),
        /// `_screen`.
        pub screen: *const DrawPixelInfo,
        /// `_screen_disable_anim`.
        pub screen_disable_anim: *const bool,
        /// The canonical settings.
        pub settings: *const SettingAddresses,
        /// `WITH_COCOA`.
        pub with_cocoa: bool,
        /// `DEDICATED`.
        pub with_dedicated: bool,
        /// `WITH_OPENGL`.
        pub with_opengl: bool,
        /// `WITH_SSE`.
        pub with_sse: bool,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// `_screen.pitch`.
#[expect(unsafe_code, reason = "a field-sized load of the native screen")]
fn screen_pitch() -> i32 {
    read_field!(services().screen, pitch)
}

/// `_screen_disable_anim`: whether the output is not to the screen, so that there can't be any
/// animation stuff and the parent class draws.
#[expect(unsafe_code, reason = "loads a native flag")]
fn screen_disable_anim() -> bool {
    // SAFETY: The contract of `blitter`: the flag lives for the process.
    unsafe { services().screen_disable_anim.read() }
}

/// `_screen.dst_ptr`.
#[expect(unsafe_code, reason = "a field-sized load of the native screen")]
fn screen_dst_ptr() -> *mut c_void {
    read_field!(services().screen, dst_ptr)
}

/// Whether `video` lies in the screen, or at its end.
#[expect(unsafe_code, reason = "field-sized loads of the native screen")]
fn is_on_screen(video: *const c_void) -> bool {
    let screen = services().screen;
    let (width, height) = (read_field!(screen, width), read_field!(screen, height));
    let end = common::pixel::<Colour>(screen_dst_ptr(), width, height, screen_pitch());
    video >= screen_dst_ptr().cast_const() && video <= end.cast_const().cast()
}

/// The canonical settings.
#[expect(unsafe_code, reason = "borrows the process-lifetime setting addresses")]
fn settings() -> &'static SettingAddresses {
    // SAFETY: The module's contract: the immutable address table lives for the process.
    unsafe { &*services().settings }
}

/// `Blitter`: how all blitters should look like. `GetName` is the registry's name of the kind.
pub trait Blitter: SpriteEncoder + Sync {
    /// `GetScreenDepth`: the screen depth this blitter works for.
    /// This is either: 8, 16, 24 or 32.
    fn screen_depth(&self) -> u8;

    /// `Draw`: draw an image to the screen, given an amount of params defined above.
    fn draw(&self, bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel);

    /// `DrawColourMappingRect`: draw a colourtable to the screen. This is: the colour of the
    /// screen is read and is looked-up in the palette to match a new colour, which then is put
    /// on the screen again.
    fn draw_colour_mapping_rect(&self, dst: *mut c_void, width: i32, height: i32, pal: PaletteID);

    /// `MoveTo`: move the destination pointer the requested amount x and y, keeping in mind any
    /// pitch and bpp of the renderer.
    fn move_to(&self, video: *mut c_void, x: i32, y: i32) -> *mut c_void;

    /// `SetPixel`: draw a pixel with a given colour on the video-buffer.
    fn set_pixel(&self, video: *mut c_void, x: i32, y: i32, colour: PixelColour);

    /// `DrawRect`: make a single horizontal line in a single colour on the video-buffer.
    fn draw_rect(&self, video: *mut c_void, width: i32, height: i32, colour: PixelColour);

    /// `DrawLine`: draw a line with a given colour.
    fn draw_line(&self, line: &Line);

    /// `CopyFromBuffer`: copy from a buffer to the screen. You can not do anything with the
    /// content of the buffer, as the blitter can store non-pixel data in it too!
    fn copy_from_buffer(&self, video: *mut c_void, src: *const c_void, width: i32, height: i32);

    /// `CopyToBuffer`: copy from the screen to a buffer. You can not do anything with the
    /// content of the buffer, as the blitter can store non-pixel data in it too!
    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32);

    /// `CopyImageToBuffer`: copy from the screen to a buffer in a palette format for 8bpp and
    /// RGBA format for 32bpp. `dst_pitch` is the pitch (byte per line) of the destination
    /// buffer.
    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    );

    /// `ScrollBuffer`: scroll the videobuffer some 'x' and 'y' value.
    fn scroll_buffer(
        &self,
        video: *mut c_void,
        area: &mut ScrollArea,
        scroll_x: i32,
        scroll_y: i32,
    );

    /// `BufferSize`: calculate how much memory there is needed for an image of this size in the
    /// video-buffer.
    fn buffer_size(&self, width: u32, height: u32) -> usize;

    /// `PaletteAnimate`: called when the 8bpp palette is changed; you should redraw all pixels
    /// on the screen that are equal to the 8bpp palette indexes `first_dirty` to
    /// `first_dirty + count_dirty`.
    fn palette_animate(&self, palette: &Palette);

    /// `UsePaletteAnimation`: check if the blitter uses palette animation at all.
    fn use_palette_animation(&self) -> PaletteAnimation;

    /// `NeedsAnimationBuffer`: does this blitter require a separate animation buffer from the
    /// video backend?
    fn needs_animation_buffer(&self) -> bool {
        false
    }

    /// `PostResize`: post resize event.
    fn post_resize(&self) {}

    /// The class's constructor, for a blitter with members: `SelectBlitter` made it.
    fn constructed(&self) {}

    /// The class's destructor: `SelectBlitter` replaces the blitter.
    fn destroyed(&self) {}
}

/// One of the twelve blitters: its place in the byte order of their names, in which the original
/// registry, a `std::map`, holds them. `OpenTTDBlitterKind` names the same values in C++.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlitterKind(u8);
crate::enum_type::impl_underlying!(BlitterKind, u8);
impl BlitterKind {
    /// `Blitter_32bppAnim`.
    pub const BPP32_ANIM: Self = Self(0);
    /// `Blitter_32bppOptimized`.
    pub const BPP32_OPTIMIZED: Self = Self(1);
    /// `Blitter_32bppSimple`.
    pub const BPP32_SIMPLE: Self = Self(2);
    /// `Blitter_32bppSSE2`.
    pub const BPP32_SSE2: Self = Self(3);
    /// `Blitter_32bppSSE2_Anim`.
    pub const BPP32_SSE2_ANIM: Self = Self(4);
    /// `Blitter_32bppSSE4`.
    pub const BPP32_SSE4: Self = Self(5);
    /// `Blitter_32bppSSE4_Anim`.
    pub const BPP32_SSE4_ANIM: Self = Self(6);
    /// `Blitter_32bppSSSE3`.
    pub const BPP32_SSSE3: Self = Self(7);
    /// `Blitter_40bppAnim`.
    pub const BPP40_ANIM: Self = Self(8);
    /// `Blitter_8bppOptimized`.
    pub const BPP8_OPTIMIZED: Self = Self(9);
    /// `Blitter_8bppSimple`.
    pub const BPP8_SIMPLE: Self = Self(10);
    /// `Blitter_Null`.
    pub const NULL: Self = Self(11);
    /// No blitter, for C++ and for [`CURRENT`] before one is selected.
    pub const INVALID: Self = Self(0xFF);

    /// Each blitter's name and description.
    const REGISTRY: [(&'static str, &'static str); 12] = [
        ("32bpp-anim", "32bpp Animation Blitter (palette animation)"),
        (
            "32bpp-optimized",
            "32bpp Optimized Blitter (no palette animation)",
        ),
        (
            "32bpp-simple",
            "32bpp Simple Blitter (no palette animation)",
        ),
        ("32bpp-sse2", "32bpp SSE2 Blitter (no palette animation)"),
        (
            "32bpp-sse2-anim",
            "32bpp partially SSE2 Animation Blitter (palette animation)",
        ),
        ("32bpp-sse4", "32bpp SSE4 Blitter (no palette animation)"),
        ("32bpp-sse4-anim", "32bpp SSE4 Blitter (palette animation)"),
        ("32bpp-ssse3", "32bpp SSSE3 Blitter (no palette animation)"),
        ("40bpp-anim", "40bpp Animation Blitter (OpenGL)"),
        (
            "8bpp-optimized",
            "8bpp Optimized Blitter (compression + all-ZoomLevel cache)",
        ),
        (
            "8bpp-simple",
            "8bpp Simple Blitter (relative slow, but never wrong)",
        ),
        ("null", "Null Blitter (does nothing)"),
    ];

    /// The name of the blitter.
    fn name(self) -> &'static str {
        Self::REGISTRY[usize::from(self.0)].0
    }

    /// Whether this build has the blitter and the computer can run it: whether the original
    /// registers its factory.
    fn is_registered(self, services: &Services) -> bool {
        match self {
            Self::NULL => true,
            _ if services.with_dedicated => false,
            Self::BPP32_SSE2 | Self::BPP32_SSE2_ANIM => services.with_sse && cpu::has_sse2(),
            Self::BPP32_SSSE3 => services.with_sse && cpu::has_ssse3(),
            Self::BPP32_SSE4 | Self::BPP32_SSE4_ANIM => services.with_sse && cpu::has_sse4_1(),
            Self::BPP40_ANIM => services.with_opengl,
            _ => true,
        }
    }

    /// `BlitterFactory::IsUsable`: is the blitter usable with the current drivers and hardware
    /// config?
    fn is_usable(self, services: &Services) -> bool {
        self != Self::BPP40_ANIM || (services.has_anim_buffer)() != 0
    }

    /// The blitters this build and computer have, in the original registry's order.
    fn registered(services: &Services) -> impl Iterator<Item = Self> {
        (0u8..)
            .zip(Self::REGISTRY)
            .map(|(kind, _)| Self(kind))
            .filter(|kind| kind.is_registered(services))
    }

    /// The blitter, or `None` for `INVALID` and for a kind that this architecture cannot run.
    #[must_use]
    pub fn blitter(self) -> Option<&'static dyn Blitter> {
        match self {
            Self::BPP32_ANIM => Some(&bpp32_anim::BLITTER),
            Self::BPP32_OPTIMIZED => Some(&bpp32_optimized::BLITTER),
            Self::BPP32_SIMPLE => Some(&bpp32_simple::BLITTER),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Self::BPP32_SSE2 => Some(&sse::SSE2),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Self::BPP32_SSE2_ANIM => Some(&sse::SSE2_ANIM),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Self::BPP32_SSE4 | Self::BPP32_SSSE3 => Some(&sse::SSSE3),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Self::BPP32_SSE4_ANIM => Some(&sse::SSE4_ANIM),
            Self::BPP40_ANIM => Some(&bpp40_anim::Bpp40Anim),
            Self::BPP8_OPTIMIZED => Some(&bpp8_optimized::BLITTER),
            Self::BPP8_SIMPLE => Some(&bpp8_simple::BLITTER),
            Self::NULL => Some(&null::Null),
            _ => None,
        }
    }
}

/// The CPU features that `HasCPUIDFlag` reads for the SSE blitters.
mod cpu {
    /// Declare one feature's test, false on other architectures.
    macro_rules! feature {
        ($function:ident, $feature:tt, $flag:literal) => {
            #[doc = concat!("`HasCPUIDFlag(", $flag, ")`.")]
            pub(super) fn $function() -> bool {
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                {
                    std::arch::is_x86_feature_detected!($feature)
                }
                #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
                {
                    false
                }
            }
        };
    }
    feature!(has_sse2, "sse2", "1, 3, 26");
    feature!(has_ssse3, "ssse3", "1, 2, 9");
    feature!(has_sse4_1, "sse4.1", "1, 2, 19");
}

/// The kind of the blitter that `SelectBlitter` made the active one.
static CURRENT: AtomicU8 = AtomicU8::new(BlitterKind::INVALID.0);

/// `BlitterFactory::GetCurrentBlitter`: the kind of the current active blitter (always set by
/// selecting one).
#[must_use]
pub fn get_current_blitter() -> Option<BlitterKind> {
    let kind = BlitterKind(CURRENT.load(Ordering::Acquire));
    (kind != BlitterKind::INVALID).then_some(kind)
}

/// `BlitterFactory::GetBlitterFactory`: the blitter with the given name, or the default one for
/// an empty name. `None` when there isn't one with the wanted name, or it is not usable.
fn get_blitter_factory(services: &Services, name: &[u8]) -> Option<BlitterKind> {
    let default_blitter = if services.with_dedicated {
        "null"
    } else if services.with_cocoa {
        "32bpp-anim"
    } else {
        "8bpp-optimized"
    };
    let bname = if name.is_empty() {
        default_blitter.as_bytes()
    } else {
        name
    };

    BlitterKind::registered(services)
        .find(|kind| native_str_equals_ignore_case(bname, kind.name().as_bytes()))
        .filter(|kind| kind.is_usable(services))
}

/// `BlitterFactory::SelectBlitter`: find the requested blitter and make it the current one. C++
/// then makes the object that forwards to it.
///
/// The original destroys the blitter it replaces after it constructed the new one. Neither is
/// used in between, and here the blitters with an animation buffer share their members.
fn select_blitter(services: &Services, name: &[u8]) -> Option<BlitterKind> {
    let kind = get_blitter_factory(services, name)?;
    if let Some(replaced) = get_current_blitter() {
        blitter_of(replaced).destroyed();
    }
    blitter_of(kind).constructed();
    CURRENT.store(kind.0, Ordering::Release);
    Some(kind)
}

/// `BlitterFactory::GetBlittersInfo`: information about the blitters.
fn get_blitters_info(services: &Services) -> String {
    let mut output = String::from("List of blitters:\n");
    for kind in BlitterKind::registered(services) {
        let (name, description) = BlitterKind::REGISTRY[usize::from(kind.0)];
        let _ = writeln!(output, "{name:>18}: {description}");
    }
    output.push('\n');
    output
}

/// Bind the native table.
///
/// # Safety
/// `services` and what it points at live for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// [`get_blitter_factory`] for C++, `INVALID` for none.
///
/// # Safety
/// `name` is readable for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_find(name: ByteSpan) -> BlitterKind {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    get_blitter_factory(services(), name).unwrap_or(BlitterKind::INVALID)
}

/// [`select_blitter`] for C++, `INVALID` for none.
///
/// # Safety
/// `name` is readable for the call.
#[expect(unsafe_code, reason = "a C ABI export that reads its name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_select(name: ByteSpan) -> BlitterKind {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    select_blitter(services(), name).unwrap_or(BlitterKind::INVALID)
}

/// [`get_blitters_info`] for C++.
///
/// # Safety
/// `output` is a live native string, to which the text is appended.
#[expect(unsafe_code, reason = "a C ABI export that appends to a native string")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitters_info(output: *mut c_void) {
    // SAFETY: This function's contract.
    unsafe { crate::string_services::append(output, get_blitters_info(services()).as_bytes()) };
}

/// The blitter that a C++ `Blitter` names.
fn blitter_of(kind: BlitterKind) -> &'static dyn Blitter {
    kind.blitter()
        .expect("only a registered kind is ever selected")
}

/// The [`Traits`] of a blitter.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_traits(kind: BlitterKind) -> Traits {
    let (name, blitter) = (kind.name(), blitter_of(kind));
    Traits {
        name: name.as_ptr(),
        name_size: name.len(),
        screen_depth: blitter.screen_depth(),
        palette_animation: blitter.use_palette_animation(),
        needs_animation_buffer: blitter.needs_animation_buffer(),
    }
}

/// `Blitter::Draw`.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "a C ABI export that borrows its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_draw(
    kind: BlitterKind,
    bp: *const BlitterParams,
    mode: BlitterMode,
    zoom: ZoomLevel,
) {
    // SAFETY: C++ passes its live record, which nothing changes during the call.
    blitter_of(kind).draw(unsafe { &*bp }, mode, zoom);
}

/// `Blitter::DrawColourMappingRect`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_draw_colour_mapping_rect(
    kind: BlitterKind,
    dst: *mut c_void,
    width: i32,
    height: i32,
    pal: PaletteID,
) {
    blitter_of(kind).draw_colour_mapping_rect(dst, width, height, pal);
}

/// `Blitter::Encode`.
///
/// # Safety
/// The records are live for the call, under the contract of [`crate::spriteloader`].
#[expect(unsafe_code, reason = "a C ABI export that borrows its records")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_encode(
    kind: BlitterKind,
    sprite_type: SpriteType,
    sprite: *const SpriteCollection,
    allocator: *mut SpriteAllocator,
) -> *mut Sprite {
    // SAFETY: This function's contract; C++ holds no other access to either record meanwhile.
    let (sprite, allocator) = unsafe { (&*sprite, &mut *allocator) };
    blitter_of(kind).encode(sprite_type, sprite, allocator)
}

/// `Blitter::MoveTo`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_move_to(
    kind: BlitterKind,
    video: *mut c_void,
    x: i32,
    y: i32,
) -> *mut c_void {
    blitter_of(kind).move_to(video, x, y)
}

/// `Blitter::SetPixel`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_set_pixel(
    kind: BlitterKind,
    video: *mut c_void,
    x: i32,
    y: i32,
    colour: u8,
) {
    blitter_of(kind).set_pixel(video, x, y, PixelColour { p: colour });
}

/// `Blitter::DrawRect`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_draw_rect(
    kind: BlitterKind,
    video: *mut c_void,
    width: i32,
    height: i32,
    colour: u8,
) {
    blitter_of(kind).draw_rect(video, width, height, PixelColour { p: colour });
}

/// `Blitter::DrawLine`.
///
/// # Safety
/// The module's contract, and `line` is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_draw_line(kind: BlitterKind, line: *const Line) {
    // SAFETY: This function's contract.
    blitter_of(kind).draw_line(unsafe { &*line });
}

/// `Blitter::CopyFromBuffer`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_copy_from_buffer(
    kind: BlitterKind,
    video: *mut c_void,
    src: *const c_void,
    width: i32,
    height: i32,
) {
    blitter_of(kind).copy_from_buffer(video, src, width, height);
}

/// `Blitter::CopyToBuffer`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_copy_to_buffer(
    kind: BlitterKind,
    video: *const c_void,
    dst: *mut c_void,
    width: i32,
    height: i32,
) {
    blitter_of(kind).copy_to_buffer(video, dst, width, height);
}

/// `Blitter::CopyImageToBuffer`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_copy_image_to_buffer(
    kind: BlitterKind,
    video: *const c_void,
    dst: *mut c_void,
    width: i32,
    height: i32,
    dst_pitch: i32,
) {
    blitter_of(kind).copy_image_to_buffer(video, dst, width, height, dst_pitch);
}

/// `Blitter::ScrollBuffer`.
///
/// # Safety
/// The module's contract, and `area` is live and exclusive for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_scroll_buffer(
    kind: BlitterKind,
    video: *mut c_void,
    area: *mut ScrollArea,
    scroll_x: i32,
    scroll_y: i32,
) {
    // SAFETY: This function's contract.
    blitter_of(kind).scroll_buffer(video, unsafe { &mut *area }, scroll_x, scroll_y);
}

/// `Blitter::BufferSize`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_buffer_size(
    kind: BlitterKind,
    width: u32,
    height: u32,
) -> usize {
    blitter_of(kind).buffer_size(width, height)
}

/// `Blitter::PaletteAnimate`.
///
/// # Safety
/// `palette` is live and unchanged for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_blitter_palette_animate(
    kind: BlitterKind,
    palette: *const Palette,
) {
    // SAFETY: This function's contract.
    blitter_of(kind).palette_animate(unsafe { &*palette });
}

/// `Blitter::PostResize`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_blitter_post_resize(kind: BlitterKind) {
    blitter_of(kind).post_resize();
}

#[cfg(test)]
pub(crate) mod tests;
