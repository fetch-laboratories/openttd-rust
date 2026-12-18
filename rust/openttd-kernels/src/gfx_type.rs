/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared graphics constants from `gfx_type.h`.

/// The number of a sprite, without mapping bits and colourtables.
pub type SpriteID = u32;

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

/// `FontSize`: available font sizes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontSize(u8);
crate::enum_type::impl_underlying!(FontSize, u8);
impl FontSize {
    /// `FS_END`: one past the last font size.
    pub const FS_END: Self = Self(4);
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextColour(u16);
crate::enum_type::impl_underlying!(TextColour, u16; to_underlying, #[cfg(test)] from_underlying);

impl TextColour {
    /// `TC_SILVER`.
    pub const TC_SILVER: Self = Self(0x01);
    /// `TC_LIGHT_BLUE`.
    pub const TC_LIGHT_BLUE: Self = Self(0x0D);
}

/// `Colour` channels: `ColourRGBA` under Emscripten, otherwise `ColourBGRA` on
/// little-endian and `ColourARGB` on big-endian hosts.
#[cfg(target_os = "emscripten")]
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub(crate) struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}
/// `Colour` channels: `ColourRGBA` under Emscripten, otherwise `ColourBGRA` on
/// little-endian and `ColourARGB` on big-endian hosts.
#[cfg(all(not(target_os = "emscripten"), target_endian = "little"))]
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub(crate) struct Colour {
    pub b: u8,
    pub g: u8,
    pub r: u8,
    pub a: u8,
}
/// `Colour` channels: `ColourRGBA` under Emscripten, otherwise `ColourBGRA` on
/// little-endian and `ColourARGB` on big-endian hosts.
#[cfg(all(not(target_os = "emscripten"), target_endian = "big"))]
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub(crate) struct Colour {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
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
    "PalSpriteID" ["sprite"] => PalSpriteID { sprite, pal };
}
