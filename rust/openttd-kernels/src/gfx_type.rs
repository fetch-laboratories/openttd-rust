/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared graphics types and constants from `gfx_type.h`.
use crate::services_assert::native_assert;
use crate::zoom_type::ZoomLevel;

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
pub(crate) const MILLISECONDS_PER_TICK: u32 = 27;

/// `Support8bpp`: modes for 8bpp support.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support8bpp(pub(crate) u8);
impl Support8bpp {
    /// No support for 8bpp by OS or hardware, force 32bpp blitters.
    pub const S8BPP_NONE: Self = Self(0);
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

/// Colour of the strings, see `_string_colourmap` in `table/string_colours.h` or
/// `docs/ottd-colourtext-palette.png`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextColour(u16);
crate::enum_type::impl_underlying!(TextColour, u16);

impl TextColour {
    /// `TC_BLUE`.
    pub const TC_BLUE: Self = Self(0x00);
    /// `TC_SILVER`.
    pub const TC_SILVER: Self = Self(0x01);
    /// `TC_RED`.
    pub const TC_RED: Self = Self(0x03);
    /// `TC_LIGHT_BROWN`.
    pub const TC_LIGHT_BROWN: Self = Self(0x05);
    /// `TC_GREEN`.
    pub const TC_GREEN: Self = Self(0x07);
    /// `TC_YELLOW`.
    pub const TC_YELLOW: Self = Self(0x08);
    /// `TC_WHITE`.
    pub const TC_WHITE: Self = Self(0x0C);
    /// `TC_LIGHT_BLUE`.
    pub const TC_LIGHT_BLUE: Self = Self(0x0D);
    /// `TC_BLACK`.
    pub const TC_BLACK: Self = Self(0x10);
    /// `TC_INVALID`.
    pub const TC_INVALID: Self = Self(0xFF);

    /// Ignore colour changes from strings.
    pub const TC_FORCED: Self = Self(0x400);

    /// Mask to test if `TextColour` (without flags) is within limits.
    pub const TC_COLOUR_MASK: Self = Self(0xFF);
    /// Mask to test if `TextColour` (with flags) is within limits.
    pub const TC_FLAGS_MASK: Self = Self(0x700);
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

/// `DrawPixelInfo`: data about how and where to blit pixels.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct DrawPixelInfo {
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
    pub zoom: ZoomLevel,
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

crate::abi::layouts! {
    fn abi_layout;
    "DrawPixelInfo" ["blitter"] => DrawPixelInfo { dst_ptr, left, top, width, height, pitch, zoom, };
    "PalSpriteID" ["sprite"] => PalSpriteID { sprite, pal };
    "Palette" ["blitter"] => Palette { palette, first_dirty, count_dirty, };
}
