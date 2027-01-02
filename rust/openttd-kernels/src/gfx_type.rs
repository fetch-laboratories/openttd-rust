/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared graphics types and constants from `gfx_type.h`.
use crate::geometry_type::Point;
use crate::industrytype::NativeVec;
use crate::services_assert::native_assert;
use crate::zoom_type::ZoomLevel;
use std::cell::{Cell, UnsafeCell};

/// The number of a sprite, without mapping bits and colourtables.
pub type SpriteID = u32;

/// The number of the cursor (sprite).
pub type CursorID = u32;

/// The number of the palette (`gfx_type.h`).
pub type PaletteID = u32;

/// `PaletteType`: palettes `OpenTTD` supports.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteType(u8);
impl PaletteType {
    /// Use the DOS palette.
    pub const PAL_DOS: Self = Self(0);
    /// Use the Windows palette.
    pub const PAL_WINDOWS: Self = Self(1);
}

/// `MILLISECONDS_PER_TICK`.
pub const MILLISECONDS_PER_TICK: u32 = 27;

/// `Support8bpp`: modes for 8bpp support.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support8bpp(pub(crate) u8);
impl Support8bpp {
    /// No support for 8bpp by OS or hardware, force 32bpp blitters.
    pub const S8BPP_NONE: Self = Self(0);
    /// Full 8bpp support by OS and hardware.
    pub const S8BPP_HARDWARE: Self = Self(2);
}

/// `FontSize`: available font sizes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontSize(u8);
crate::enum_type::impl_underlying!(FontSize, u8);
impl FontSize {
    /// Index of the normal font in the font tables.
    pub const FS_NORMAL: Self = Self(0);
    /// Index of the small font in the font tables.
    pub const FS_SMALL: Self = Self(1);
    /// Index of the large font in the font tables.
    pub const FS_LARGE: Self = Self(2);
    /// Index of the monospaced font in the font tables.
    pub const FS_MONO: Self = Self(3);
    /// `FS_END`: one past the last font size.
    pub const FS_END: Self = Self(4);

    /// The font size as an index into a table with an entry for each.
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// `FontSizes`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontSizes(u8);
openttd_core::impl_enum_bitset!(FontSizes, FontSize, u8; EMPTY, from_element, set, test);
impl FontSizes {
    /// `FONTSIZES_REQUIRED`: mask of font sizes required to be present.
    pub const REQUIRED: Self = Self::EMPTY
        .set(FontSize::FS_NORMAL)
        .set(FontSize::FS_SMALL)
        .set(FontSize::FS_LARGE);
    /// `FONTSIZES_ALL`: mask of all font sizes.
    pub const ALL: Self = Self::REQUIRED.set(FontSize::FS_MONO);

    /// The sizes in the set, in order.
    pub(crate) fn iter(self) -> impl Iterator<Item = FontSize> {
        (0..FontSize::FS_END.0)
            .map(FontSize)
            .filter(move |&fs| self.test(fs))
    }
}

/// `FontSizeToName`.
pub(crate) fn font_size_to_name(fs: FontSize) -> &'static str {
    const SIZE_TO_NAME: [&str; FontSize::FS_END.index()] = ["medium", "small", "large", "mono"];
    native_assert!(fs < FontSize::FS_END);
    SIZE_TO_NAME[fs.index()]
}

/// Native `gfx_type.h::Colours`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Colours(u8);
crate::enum_type::impl_underlying!(Colours, u8);

impl Colours {
    /// Beginning of the native colour range.
    pub const COLOUR_BEGIN: Self = Self(0);
    /// Native `COLOUR_DARK_BLUE`, which the pin defines as `COLOUR_BEGIN` (`gfx_type.h:284`).
    pub const COLOUR_DARK_BLUE: Self = Self::COLOUR_BEGIN;
    /// Native `COLOUR_PALE_GREEN`.
    pub const COLOUR_PALE_GREEN: Self = Self(1);
    /// Native `COLOUR_PINK`.
    pub const COLOUR_PINK: Self = Self(2);
    /// Native `COLOUR_YELLOW`.
    pub const COLOUR_YELLOW: Self = Self(Self::COLOUR_PINK.0 + 1);
    /// Native `COLOUR_RED`.
    pub const COLOUR_RED: Self = Self(4);
    /// Native `COLOUR_LIGHT_BLUE`.
    pub const COLOUR_LIGHT_BLUE: Self = Self(5);
    /// Native `COLOUR_GREEN`.
    pub const COLOUR_GREEN: Self = Self(6);
    /// Native `COLOUR_DARK_GREEN`.
    pub const COLOUR_DARK_GREEN: Self = Self(7);
    /// Native `COLOUR_BLUE`.
    pub const COLOUR_BLUE: Self = Self(8);
    /// Native `COLOUR_CREAM`.
    pub const COLOUR_CREAM: Self = Self(9);
    /// Native `COLOUR_MAUVE`.
    pub const COLOUR_MAUVE: Self = Self(10);
    /// Native `COLOUR_PURPLE`.
    pub const COLOUR_PURPLE: Self = Self(11);
    /// Native `COLOUR_ORANGE`.
    pub const COLOUR_ORANGE: Self = Self(12);
    /// Native `COLOUR_BROWN`.
    pub const COLOUR_BROWN: Self = Self(13);
    /// Native `COLOUR_GREY`.
    pub const COLOUR_GREY: Self = Self(14);
    /// Native `COLOUR_WHITE`.
    pub const COLOUR_WHITE: Self = Self(15);
    /// End of the native colour range, also the random-colour setting.
    pub const COLOUR_END: Self = Self(16);
    /// Native invalid colour sentinel.
    pub const INVALID_COLOUR: Self = Self(0xFF);
}

/// Colour of the strings, see `_string_colourmap` in `table/string_colours.rs` or
/// `docs/ottd-colourtext-palette.png`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Hash)]
pub struct TextColour(u16);
crate::enum_type::impl_underlying!(TextColour, u16);

impl TextColour {
    /// `TC_BEGIN`: used for iterations.
    pub const TC_BEGIN: Self = Self(0x00);
    /// `TC_FROMSTRING`: the colour that the string itself begins with.
    pub const TC_FROMSTRING: Self = Self(0x00);
    /// `TC_BLUE`.
    pub const TC_BLUE: Self = Self(0x00);
    /// `TC_SILVER`.
    pub const TC_SILVER: Self = Self(0x01);
    /// `TC_GOLD`.
    pub const TC_GOLD: Self = Self(0x02);
    /// `TC_RED`.
    pub const TC_RED: Self = Self(0x03);
    /// `TC_ORANGE`.
    pub const TC_ORANGE: Self = Self(0x06);
    /// `TC_LIGHT_BROWN`.
    pub const TC_LIGHT_BROWN: Self = Self(0x05);
    /// `TC_GREEN`.
    pub const TC_GREEN: Self = Self(0x07);
    /// `TC_YELLOW`.
    pub const TC_YELLOW: Self = Self(0x08);
    /// `TC_DARK_GREEN`.
    pub const TC_DARK_GREEN: Self = Self(0x09);
    /// `TC_WHITE`.
    pub const TC_WHITE: Self = Self(0x0C);
    /// `TC_LIGHT_BLUE`.
    pub const TC_LIGHT_BLUE: Self = Self(0x0D);
    /// `TC_GREY`.
    pub const TC_GREY: Self = Self(0x0E);
    /// `TC_BLACK`.
    pub const TC_BLACK: Self = Self(0x10);
    /// `TC_END`: used for iterations.
    pub const TC_END: Self = Self(0x11);
    /// `TC_INVALID`.
    pub const TC_INVALID: Self = Self(0xFF);

    /// Colour value is already a real palette colour index, not an index of a `StringColour`.
    pub const TC_IS_PALETTE_COLOUR: Self = Self(0x100);
    /// Do not add shading to this text colour.
    pub const TC_NO_SHADE: Self = Self(0x200);
    /// Ignore colour changes from strings.
    pub const TC_FORCED: Self = Self(0x400);

    /// Mask to test if `TextColour` (without flags) is within limits.
    pub const TC_COLOUR_MASK: Self = Self(0xFF);
    /// Mask to test if `TextColour` (with flags) is within limits.
    pub const TC_FLAGS_MASK: Self = Self(0x700);

    /// `HasFlag(self, flag)`: whether a flag is set.
    pub(crate) const fn has_flag(self, flag: Self) -> bool {
        self.0 & flag.0 != 0
    }

    /// `self | flag`.
    #[must_use]
    pub const fn with_flag(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    /// The colour without its three flags.
    pub(crate) const fn without_flags(self) -> Self {
        Self(self.0 & !(Self::TC_NO_SHADE.0 | Self::TC_IS_PALETTE_COLOUR.0 | Self::TC_FORCED.0))
    }
}

/// Declare `Colour` with its channels in the order they have in memory.
macro_rules! colour {
    ($($channel:ident),+) => {
        /// `Colour`: packed colour to access the alpha, red, green, and blue channels from a
        /// 32 bit number; `ColourBGRA` on little-endian and `ColourARGB` on big-endian hosts.
        #[repr(C, align(4))]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Colour {
            $(
                #[doc = concat!("The `", stringify!($channel), "` channel.")]
                pub $channel: u8,
            )+
        }

        impl Colour {
            /// `Colour(data)`: the colour in the correct packed format.
            #[must_use]
            pub const fn from_data(data: u32) -> Self {
                let [$($channel),+] = data.to_ne_bytes();
                Self { $($channel),+ }
            }

            /// `data`: conversion of the channel information to a 32 bit number.
            #[must_use]
            pub const fn data(self) -> u32 {
                u32::from_ne_bytes([$(self.$channel),+])
            }
        }
    };
}
#[cfg(target_endian = "little")]
colour!(b, g, r, a);
#[cfg(target_endian = "big")]
colour!(a, r, g, b);

impl Colour {
    /// `Colour(r, g, b, a)`.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        let mut colour = Self::from_data(0);
        (colour.r, colour.g, colour.b, colour.a) = (r, g, b, a);
        colour
    }
}

/// `PixelColour`: an 8bpp pixel, as an index of the palette.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelColour {
    /// Palette index.
    pub p: u8,
}

impl PixelColour {
    /// `ToTextColour`.
    /// `ToTextColour`: convert this palette colour to a [`TextColour`] with `TC_IS_PALETTE_COLOUR`.
    #[must_use]
    pub const fn to_text_colour(self) -> TextColour {
        TextColour(self.p as u16 | TextColour::TC_IS_PALETTE_COLOUR.0)
    }
}

/// `PALETTE_ANIM_SIZE`: number of animated colours.
pub const PALETTE_ANIM_SIZE: u8 = 28;
/// `PALETTE_ANIM_START`: index in the `_palettes` array from which all animations are taking
/// places (`table/palettes.h`).
pub const PALETTE_ANIM_START: u8 = 227;

/// `Palette`: information about the currently used palette.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct Palette {
    /// Current palette. Entry 0 has to be always fully transparent!
    pub palette: [Colour; 256],
    /// The first dirty element.
    pub first_dirty: i32,
    /// The number of dirty elements.
    pub count_dirty: i32,
}

/// `SpriteType`: types of sprites that might be loaded.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteType(u8);
crate::enum_type::impl_underlying!(SpriteType, u8);
impl SpriteType {
    /// The most basic (normal) sprite
    pub const Normal: Self = Self(0);
    /// Special sprite for the map generator
    pub const MapGen: Self = Self(1);
    /// A sprite used for fonts
    pub const Font: Self = Self(2);
    /// Recolour sprite
    pub const Recolour: Self = Self(3);
    /// Pseudosprite or other unusable sprite, used only internally
    pub const Invalid: Self = Self(4);
}

/// `PalSpriteID`: combination of a palette sprite and a 'real' sprite.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PalSpriteID {
    /// The 'real' sprite.
    pub sprite: SpriteID,
    /// The palette (use `PAL_NONE`) if not needed).
    pub pal: PaletteID,
}

impl PalSpriteID {
    /// `{sprite, pal}`.
    #[must_use]
    pub const fn new(sprite: SpriteID, pal: PaletteID) -> Self {
        Self { sprite, pal }
    }
}

/// `CursorSprite`: a sprite of the cursor.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorSprite {
    /// Image.
    pub image: PalSpriteID,
    /// Relative position.
    pub pos: Point,
}

/// `WindowKeyCodes`: the keys, with the state of the modifier keys.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowKeyCodes(u16);
crate::enum_type::impl_underlying!(WindowKeyCodes, u16; to_underlying, from_underlying);
impl WindowKeyCodes {
    /// `self | key`: the key with this modifier held.
    #[must_use]
    pub const fn with(self, key: Self) -> Self {
        Self(self.0 | key.0)
    }
    /// `self | 'C'`: the key of a character with this modifier held.
    #[must_use]
    pub const fn with_character(self, character: u8) -> Self {
        Self(self.0 | character as u16)
    }
    /// `(self & bits) != 0`.
    pub(crate) const fn contains(self, bits: Self) -> bool {
        self.0 & bits.0 != 0
    }
    /// `self & ~bits`.
    pub(crate) const fn without(self, bits: Self) -> Self {
        Self(self.0 & !bits.0)
    }
    /// Shift is held.
    pub const WKC_SHIFT: Self = Self(0x8000);
    /// Ctrl is held.
    pub const WKC_CTRL: Self = Self(0x4000);
    /// Alt is held.
    pub const WKC_ALT: Self = Self(0x2000);
    /// The meta key is held.
    pub const WKC_META: Self = Self(0x1000);
    /// Fake keycode bit to indicate global hotkeys
    pub const WKC_GLOBAL_HOTKEY: Self = Self(0x0800);
    /// All modifiers.
    pub const WKC_SPECIAL_KEYS: Self = Self(
        Self::WKC_SHIFT.0
            | Self::WKC_CTRL.0
            | Self::WKC_ALT.0
            | Self::WKC_META.0
            | Self::WKC_GLOBAL_HOTKEY.0,
    );
    /// No key (`WKC_NONE`).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub const WKC_NONE: Self = Self(0);
    /// Escape.
    pub const WKC_ESC: Self = Self(1);
    /// Backspace.
    pub const WKC_BACKSPACE: Self = Self(2);
    /// Insert.
    pub const WKC_INSERT: Self = Self(3);
    /// Delete.
    pub const WKC_DELETE: Self = Self(4);
    /// Page up.
    pub const WKC_PAGEUP: Self = Self(5);
    /// Page down.
    pub const WKC_PAGEDOWN: Self = Self(6);
    /// End.
    pub const WKC_END: Self = Self(7);
    /// Home.
    pub const WKC_HOME: Self = Self(8);
    /// Arrow to the left.
    pub const WKC_LEFT: Self = Self(9);
    /// Arrow up.
    pub const WKC_UP: Self = Self(10);
    /// The right arrow key.
    pub const WKC_RIGHT: Self = Self(11);
    /// Arrow down.
    pub const WKC_DOWN: Self = Self(12);
    /// Return.
    pub const WKC_RETURN: Self = Self(13);
    /// Space.
    pub const WKC_TAB: Self = Self(14);
    /// The space bar.
    pub const WKC_SPACE: Self = Self(32);
    /// Function key 1.
    pub const WKC_F1: Self = Self(33);
    /// Function key 2.
    pub const WKC_F2: Self = Self(34);
    /// Function key 3.
    pub const WKC_F3: Self = Self(35);
    /// Function key 4.
    pub const WKC_F4: Self = Self(36);
    /// Function key 5.
    pub const WKC_F5: Self = Self(37);
    /// Function key 6.
    pub const WKC_F6: Self = Self(38);
    /// Function key 7.
    pub const WKC_F7: Self = Self(39);
    /// Function key 8.
    pub const WKC_F8: Self = Self(40);
    /// Function key 9.
    pub const WKC_F9: Self = Self(41);
    /// Function key 10.
    pub const WKC_F10: Self = Self(42);
    /// Function key 11.
    pub const WKC_F11: Self = Self(43);
    /// Function key 12.
    pub const WKC_F12: Self = Self(44);
    /// Backquote is the key left of "1": we only store this key here, no matter what character is
    /// really mapped to it on a particular keyboard.
    pub const WKC_BACKQUOTE: Self = Self(45);
    /// Pause.
    pub const WKC_PAUSE: Self = Self(46);
    /// Divide, of the numerical keyboard, as those that follow.
    pub const WKC_NUM_DIV: Self = Self(138);
    /// Multiply.
    pub const WKC_NUM_MUL: Self = Self(139);
    /// Minus.
    pub const WKC_NUM_MINUS: Self = Self(140);
    /// Plus.
    pub const WKC_NUM_PLUS: Self = Self(141);
    /// Enter.
    pub const WKC_NUM_ENTER: Self = Self(142);
    /// The decimal point.
    pub const WKC_NUM_DECIMAL: Self = Self(143);
    /// / Forward slash
    pub const WKC_SLASH: Self = Self(144);
    /// ; Semicolon
    pub const WKC_SEMICOLON: Self = Self(145);
    /// = Equals
    pub const WKC_EQUALS: Self = Self(146);
    /// [ Left square bracket
    pub const WKC_L_BRACKET: Self = Self(147);
    /// \ Backslash
    pub const WKC_BACKSLASH: Self = Self(148);
    /// ] Right square bracket
    pub const WKC_R_BRACKET: Self = Self(149);
    /// ' Single quote
    pub const WKC_SINGLEQUOTE: Self = Self(150);
    /// , Comma
    pub const WKC_COMMA: Self = Self(151);
    /// . Period
    pub const WKC_PERIOD: Self = Self(152);
    /// - Minus
    pub const WKC_MINUS: Self = Self(153);
}

/// `StringAlignment`: how to align the to-be drawn text.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringAlignment(u8);
crate::enum_type::impl_underlying!(StringAlignment, u8; to_underlying);
impl StringAlignment {
    /// Left align the text.
    pub const SA_LEFT: Self = Self(0);
    /// Horizontally center the text.
    pub const SA_HOR_CENTER: Self = Self(1 << 0);
    /// Right align the text (must be a single bit).
    pub const SA_RIGHT: Self = Self(2);
    /// Mask for horizontal alignment.
    pub const SA_HOR_MASK: Self = Self(3);

    /// Top align the text.
    pub const SA_TOP: Self = Self(0);
    /// Vertically center the text.
    pub const SA_VERT_CENTER: Self = Self(1 << 2);
    /// Bottom align the text.
    pub const SA_BOTTOM: Self = Self(2 << 2);
    /// Mask for vertical alignment.
    pub const SA_VERT_MASK: Self = Self(3 << 2);

    /// Force the alignment, i.e. don't swap for RTL languages.
    pub const SA_FORCE: Self = Self(1 << 4);

    /// Center both horizontally and vertically.
    pub const SA_CENTER: Self = Self(Self::SA_HOR_CENTER.0 | Self::SA_VERT_CENTER.0);

    /// `self & flag`: whether a flag is set.
    pub(crate) const fn has_flag(self, flag: Self) -> bool {
        self.0 & flag.0 != 0
    }

    /// `self & SA_HOR_MASK`.
    pub(crate) const fn horizontal(self) -> Self {
        Self(self.0 & Self::SA_HOR_MASK.0)
    }

    /// `self & SA_VERT_MASK`.
    pub(crate) const fn vertical(self) -> Self {
        Self(self.0 & Self::SA_VERT_MASK.0)
    }

    /// `self ^ flag`.
    pub(crate) const fn toggled(self, flag: Self) -> Self {
        Self(self.0 ^ flag.0)
    }

    /// `self | flag`.
    #[must_use]
    pub const fn with(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }
}

/// `FillRectMode`: define the operation `GfxFillRect` performs.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillRectMode(u8);
impl FillRectMode {
    /// Draw only every second pixel, used for greying-out
    pub const FILLRECT_CHECKER: Self = Self(1);
    /// Apply a recolour sprite to the screen content
    pub const FILLRECT_RECOLOUR: Self = Self(2);
}

/// What fills an area: a [`FillRectMode`] and the member of
/// `std::variant<PixelColour, PaletteID>` that goes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// `FILLRECT_OPAQUE`: fill the area with a single colour.
    Opaque(PixelColour),
    /// `FILLRECT_CHECKER`: draw only every second pixel, used for greying-out.
    Checker(PixelColour),
    /// `FILLRECT_RECOLOUR`: apply a recolour sprite to the screen content.
    Recolour(PaletteID),
}

crate::abi::shared_records! {
    fn abi_record;
    /// `DrawPixelInfo`: data about how and where to blit pixels.
    #[derive(Clone, Copy, Debug)]
    "DrawPixelInfo" ["gfx"] => pub struct DrawPixelInfo {
        /// The buffer's first pixel.
        pub dst_ptr: *mut std::ffi::c_void,
        /// The left of the area.
        pub left: i32,
        /// The top of the area.
        pub top: i32,
        /// The width of the area.
        pub width: i32,
        /// The height of the area.
        pub height: i32,
        /// Pixels from row to row.
        pub pitch: i32,
        /// The zoom level.
        pub zoom: ZoomLevel => "ZoomLevel",
    }
    /// `SubSprite`: used to only draw a part of the sprite.
    ///
    /// Draw the subsprite in the rect (`sprite_x_offset + left`, `sprite_y_offset + top`) to
    /// (`sprite_x_offset + right`, `sprite_y_offset + bottom`).
    /// Both corners are included in the drawing area.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "SubSprite" ["gfx"] => pub struct SubSprite {
        /// The left edge.
        pub left: i32,
        /// The top edge.
        pub top: i32,
        /// The right edge.
        pub right: i32,
        /// The bottom edge.
        pub bottom: i32,
    }
    /// `AnimCursor`: a single sprite of a list of animated cursors.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "AnimCursor" ["gfx"] => pub struct AnimCursor {
        /// The sprite.
        pub sprite: CursorID,
        /// Amount of ticks this sprite will be shown
        pub display_time: u8,
    }
    /// `CursorVars`: collection of variables for cursor-display.
    ///
    /// C++ writes the members of the
    /// mouse's position, wheel and mode in place and reads the others.
    #[derive(Debug)]
    "CursorVarsRecord" ["gfx"] => pub struct CursorVarsRecord {
        /// Logical mouse position
        pub pos: Cell<Point> => "Point",
        /// Relative mouse movement in this tick
        pub delta: Cell<Point> => "Point",
        /// Mouse wheel movement
        pub wheel: Cell<i32>,
        /// Mouse is moving, but cursor is not (used for scrolling)
        pub fix_at: Cell<bool>,
        /// 2D wheel scrolling for moving around the map
        pub wheel_moved: Cell<bool>,
        /// The vertical scrolling.
        pub v_wheel: Cell<f32> => "float",
        /// The horizontal scrolling.
        pub h_wheel: Cell<f32> => "float",
        /// Sprites comprising cursor. Only `gfx_func::cursor` changes them.
        pub sprites: UnsafeCell<NativeVec<CursorSprite>> => "RustVector<CursorSprite>",
        /// Union of sprite properties: the offset.
        pub total_offs: Cell<Point> => "Point",
        /// Union of sprite properties: the size.
        pub total_size: Cell<Point> => "Point",
        /// Position of the bounding-box for drawing
        pub draw_pos: Cell<Point> => "Point",
        /// Size of the bounding-box for drawing
        pub draw_size: Cell<Point> => "Point",
        /// Cursor is visible
        pub visible: Cell<bool>,
        /// The rect occupied by the mouse is dirty (redraw)
        pub dirty: Cell<bool>,
        /// Mouse inside this window, determines drawing logic
        pub in_window: Cell<bool>,
        /// Vehicle chain is dragged
        pub vehchain: Cell<bool>,
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Colour" ["gfx"] => Colour { r, g, b, a, };
    "CursorSprite" ["gfx"] => CursorSprite { image, pos };
    "PalSpriteID" ["sprite"] => PalSpriteID { sprite, pal };
    "Palette" ["blitter"] => Palette { palette, first_dirty, count_dirty, };
}

/// Field-sized reads of a live [`DrawPixelInfo`].
impl DrawPixelInfo {
    crate::raw_field::record_accessors! {
        dpi: Self => dpi;
        get left: i32;
        get top: i32;
        get width: i32;
        get height: i32;
    }
}
