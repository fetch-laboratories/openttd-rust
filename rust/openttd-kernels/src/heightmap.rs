/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Reading heightmap images (`heightmap.cpp` and `heightmap.h`): the format dispatch, the
//! dimension limits and the conversion of each image to greyscale.
//!
//! libpng (with its `setjmp` frame), the BMP codec of `bmp.cpp` and the file objects stay
//! C++: each decoder step is one call of the native `Input`, and what it decodes (libpng's
//! rows and palette, `BmpData`'s palette and bitmap) stays valid and unchanged until the
//! read calls `finish`. The image-data bodies read that memory through the raw pointers
//! the decoder returned, for the dimensions, channels and depth it reported.
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::DetailedFileType;
use crate::gfx_type::Colour;
use crate::map_type::MAX_MAP_SIZE;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::{
    STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE, STR_ERROR_HEIGHTMAP_TOO_LARGE, STR_ERROR_PNGMAP,
    STR_ERROR_PNGMAP_FILE_NOT_FOUND, STR_ERROR_PNGMAP_IMAGE_TYPE, STR_ERROR_PNGMAP_MISC,
};
use std::ffi::c_void;

/// Order of these enums has to be the same as in `lang/english.txt`.
/// Otherwise you will get inconsistent behaviour. Retains every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeightmapRotation(pub u8);
impl HeightmapRotation {
    /// Rotate the map counter clockwise 45 degrees.
    pub(crate) const HM_COUNTER_CLOCKWISE: Self = Self(0);
    /// Rotate the map clockwise 45 degrees.
    pub(crate) const HM_CLOCKWISE: Self = Self(1);
}
/// Raw adapter for `HeightmapRotation::HM_COUNTER_CLOCKWISE`.
pub(crate) const HM_COUNTER_CLOCKWISE: u8 = HeightmapRotation::HM_COUNTER_CLOCKWISE.0;
/// Raw adapter for `HeightmapRotation::HM_CLOCKWISE`.
pub(crate) const HM_CLOCKWISE: u8 = HeightmapRotation::HM_CLOCKWISE.0;

/// Maximum number of pixels for one dimension of a heightmap image.
/// Do not allow images for which the longest side is twice the maximum number of
/// tiles along the longest side of the (tile) map.
pub(crate) const MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS: u32 = 2 * MAX_MAP_SIZE;

/// Maximum size in pixels of the heightmap image.
const MAX_HEIGHTMAP_SIZE_PIXELS: u32 = 256 << 20; // ~256 million
// When loading a PNG or BMP the 24 bpp variant requires at least 4 bytes per pixel
// of memory to load the data. Make sure the "reasonable" limit is well within the
// maximum amount of memory allocatable on 32 bit platforms.
const _: () = assert!(MAX_HEIGHTMAP_SIZE_PIXELS < u32::MAX / 8);

/// The decoder step succeeded.
pub const DECODE_OK: u8 = 0;
/// `FioFOpenFile` found no file; any other status is a libpng or `BmpReadHeader` failure.
pub const DECODE_NOT_FOUND: u8 = 1;

/// libpng results after `png_read_png`; rows and RGB palette triples live until `finish`.
#[repr(C)]
pub struct Png {
    /// `png_get_image_width`.
    pub width: u32,
    /// `png_get_image_height`.
    pub height: u32,
    /// `png_get_rows`: one row pointer per image line.
    pub rows: *const *const u8,
    /// `png_get_PLTE`'s palette, as RGB byte triples; null without a palette.
    pub palette: *const u8,
    /// `png_get_PLTE`'s palette size.
    pub palette_size: i32,
    /// `png_get_channels`.
    pub channels: u8,
    /// `png_get_bit_depth`.
    pub bit_depth: u8,
    /// `png_get_color_type(...) == PNG_COLOR_TYPE_PALETTE`.
    pub has_palette: bool,
}

/// `BmpInfo` and `BmpData` fields; palette and bitmap live until `finish`.
#[repr(C)]
pub struct Bmp {
    /// `BmpInfo::width`.
    pub width: u32,
    /// `BmpInfo::height`.
    pub height: u32,
    /// `BmpInfo::palette_size`.
    pub palette_size: u32,
    /// `BmpData::palette`'s elements.
    pub palette: *const Colour,
    /// `BmpData::palette`'s size.
    pub palette_len: usize,
    /// `BmpData::bitmap`'s elements.
    pub bitmap: *const u8,
    /// `BmpInfo::bpp`.
    pub bpp: u16,
}

/// The native decoder of one synchronous read.
#[repr(C)]
pub struct Input {
    /// The C++ input the steps take.
    pub context: *mut c_void,
    /// The type of `_file_to_saveload`, whose name it fixes as the file to read.
    pub source: extern "C" fn(*mut c_void) -> u8,
    /// Open the file and `png_read_png` it.
    pub png: extern "C" fn(*mut c_void, *mut Png) -> u8,
    /// Open the file and `BmpReadHeader` it.
    pub bmp_header: extern "C" fn(*mut c_void, *mut Bmp) -> u8,
    /// `BmpReadBitmap` of the file `bmp_header` read.
    pub bmp_bitmap: extern "C" fn(*mut c_void, *mut Bmp) -> bool,
    /// Release every codec resource; it may run when none was acquired.
    pub finish: extern "C" fn(*mut c_void),
}

/// A read image: its dimensions and, when requested, one greyscale byte per pixel.
pub(crate) struct Image {
    pub width: u32,
    pub height: u32,
    pub map: Vec<u8>,
}

/// `IsValidHeightmapDimension`: check whether the loaded dimension of the heightmap image
/// are considered valid enough to attempt to load the image. In other words, the width and
/// height are not beyond the `MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS` limit and the total
/// number of pixels does not exceed `MAX_HEIGHTMAP_SIZE_PIXELS`. A width or height less
/// than 1 are disallowed too. True iff the dimensions are within the limits.
fn is_valid_heightmap_dimension(width: usize, height: usize) -> bool {
    (width as u64).wrapping_mul(height as u64) <= u64::from(MAX_HEIGHTMAP_SIZE_PIXELS)
        && width > 0
        && width <= MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS as usize
        && height > 0
        && height <= MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS as usize
}

/// `RGBToGreyscale`: convert RGB colours to Greyscale using 29.9% Red, 58.7% Green,
/// 11.4% Blue (average luminosity formula, NTSC Colour Space).
#[allow(
    clippy::cast_possible_truncation,
    reason = "RGBToGreyscale's int result returned as uint8_t"
)]
fn rgb_to_greyscale(red: u8, green: u8, blue: u8) -> u8 {
    /* To avoid doubles and stuff, multiply it with a total of 65536 (16bits), then
     *  divide by it to normalize the value to a byte again. */
    ((u32::from(red) * 19595 + u32::from(green) * 38470 + u32::from(blue) * 7471) / 65536) as u8
}

/// `ShowErrorMessage(GetEncodedString(summary), GetEncodedString(detail), WL_ERROR)`.
fn show_error(summary: StringID, detail: StringID) {
    show_error_message(
        &get_encoded_string(summary, &[]),
        &get_encoded_string(detail, &[]),
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::INVALID,
    );
}

/// `ReadHeightmapPNGImageData`: the PNG Heightmap loader.
///
/// # Safety
/// `png` holds libpng's live rows and palette for its dimensions and channels.
#[allow(unsafe_code)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ReadHeightmapPNGImageData's int palette index and 256 * i / palette_size stored as uint8_t"
)]
unsafe fn read_heightmap_png_image_data(map: &mut [u8], png: &Png) {
    let mut gray_palette = [0_u8; 256];
    let has_palette = png.has_palette;
    let channels = u32::from(png.channels);

    /* Get palette and convert it to greyscale */
    if has_palette {
        let palette_size = png.palette_size;
        let mut all_gray = true;

        let mut i = 0;
        while i < palette_size && (palette_size != 16 || all_gray) {
            // SAFETY: libpng's palette holds `palette_size` `png_color`s of three bytes:
            // `red`, `green` and `blue`.
            let channel =
                |offset: usize| unsafe { png.palette.add(3 * i as usize + offset).read() };
            let (red, green, blue) = (channel(0), channel(1), channel(2));
            all_gray &= red == green && red == blue;
            gray_palette[i as usize] = rgb_to_greyscale(red, green, blue);
            i += 1;
        }

        // For a non-gray palette of size 16 we assume that
        // the order of the palette determines the height;
        // the first entry is the sea (level 0), the second one
        // level 1, etc.
        if palette_size == 16 && !all_gray {
            for i in 0..palette_size {
                gray_palette[i as usize] = (256 * i / palette_size) as u8;
            }
        }
    }

    let row_pointers = png.rows;

    /* Read the raw image data and convert in 8-bit greyscale */
    for x in 0..png.width {
        for y in 0..png.height {
            let pixel = &mut map[(y * png.width + x) as usize];
            let x_offset = (x * channels) as usize;
            // SAFETY: One row pointer per image line, each `width * channels` bytes.
            let row = unsafe { row_pointers.add(y as usize).read() };
            // SAFETY: As `row`.
            let at = |i: usize| unsafe { row.add(x_offset + i).read() };

            if has_palette {
                *pixel = gray_palette[usize::from(at(0))];
            } else if channels == 3 {
                *pixel = rgb_to_greyscale(at(0), at(1), at(2));
            } else {
                *pixel = at(0);
            }
        }
    }
}

/// `ReadHeightmapPNG`: reads the heightmap and/or size of the heightmap from a PNG file.
/// Without `want_map` only the size of the PNG is read, otherwise a map with greyscale
/// pixels is allocated and returned with it.
#[allow(unsafe_code)]
fn read_heightmap_png(input: &Input, want_map: bool) -> Option<Image> {
    let mut png = Png {
        width: 0,
        height: 0,
        rows: std::ptr::null(),
        palette: std::ptr::null(),
        palette_size: 0,
        channels: 0,
        bit_depth: 0,
        has_palette: false,
    };
    // Allocate memory and read image, without alpha or 16-bit samples
    // (result is either 8-bit indexed/greyscale or 24-bit RGB): the decoder's `png` step.
    match (input.png)(input.context, &raw mut png) {
        DECODE_OK => {}
        DECODE_NOT_FOUND => {
            show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
            (input.finish)(input.context);
            return None;
        }
        _ => {
            show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_MISC);
            (input.finish)(input.context);
            return None;
        }
    }

    /* Maps of wrong colour-depth are not used.
     * (this should have been taken care of by stripping alpha and 16-bit samples on load) */
    if (png.channels != 1) && (png.channels != 3) && (png.bit_depth != 8) {
        show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_IMAGE_TYPE);
        (input.finish)(input.context);
        return None;
    }

    let width = png.width;
    let height = png.height;

    if !is_valid_heightmap_dimension(width as usize, height as usize) {
        show_error(STR_ERROR_PNGMAP, STR_ERROR_HEIGHTMAP_TOO_LARGE);
        (input.finish)(input.context);
        return None;
    }

    let mut map = Vec::new();
    if want_map {
        map.resize(width as usize * height as usize, 0);
        // SAFETY: The decoder's rows and palette stay live until `finish` below.
        unsafe { read_heightmap_png_image_data(&mut map, &png) };
    }

    (input.finish)(input.context);
    Some(Image { width, height, map })
}

/// `ReadHeightmapBMPImageData`: the BMP Heightmap loader.
///
/// # Safety
/// `bmp` holds `BmpData`'s live palette and bitmap for its dimensions and depth.
#[allow(unsafe_code)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "ReadHeightmapBMPImageData's 256 * i / info.palette_size stored as uint8_t"
)]
unsafe fn read_heightmap_bmp_image_data(map: &mut [u8], bmp: &Bmp) {
    let mut gray_palette = [0_u8; 256];

    if bmp.palette_len != 0 {
        let mut all_gray = true;

        if bmp.palette_size == 2 {
            // For a palette of size 2 we assume that the order of the palette determines the height;
            // the first entry is the sea (level 0), the second one is the land (level 1)
            gray_palette[0] = 0;
            gray_palette[1] = 16;
        } else {
            let mut i = 0;
            while i < bmp.palette_size && (bmp.palette_size != 16 || all_gray) {
                let c = bmp.palette.wrapping_add(i as usize);
                // SAFETY: `BmpReadHeader` sized the palette to `palette_size` `Colour`s, read
                // here one channel at a time.
                let (red, green, blue) = unsafe {
                    (
                        std::ptr::addr_of!((*c).r).read(),
                        std::ptr::addr_of!((*c).g).read(),
                        std::ptr::addr_of!((*c).b).read(),
                    )
                };
                all_gray &= red == green && red == blue;
                gray_palette[i as usize] = rgb_to_greyscale(red, green, blue);
                i += 1;
            }

            // For a non-gray palette of size 16 we assume that
            // the order of the palette determines the height;
            // the first entry is the sea (level 0), the second one
            // level 1, etc.
            if bmp.palette_size == 16 && !all_gray {
                for i in 0..bmp.palette_size {
                    gray_palette[i as usize] = (256 * i / bmp.palette_size) as u8;
                }
            }
        }
    }

    /* Read the raw image data and convert in 8-bit greyscale */
    let width = bmp.width as usize;
    for y in 0..bmp.height as usize {
        // SAFETY: `BmpReadBitmap` stores three bytes per pixel at 24 bpp and one byte per
        // pixel at 1, 4 and 8 bpp, `width` pixels per line.
        let mut bitmap = unsafe {
            bmp.bitmap
                .add(y * width * if bmp.bpp == 24 { 3 } else { 1 })
        };

        for pixel in &mut map[y * width..(y + 1) * width] {
            if bmp.bpp == 24 {
                // SAFETY: As `bitmap`.
                *pixel = unsafe {
                    rgb_to_greyscale(bitmap.read(), bitmap.add(1).read(), bitmap.add(2).read())
                };
                // SAFETY: As `bitmap`; one past the line's end at most.
                bitmap = unsafe { bitmap.add(3) };
            } else {
                // SAFETY: As `bitmap`.
                *pixel = gray_palette[usize::from(unsafe { bitmap.read() })];
                // SAFETY: As `bitmap`; one past the line's end at most.
                bitmap = unsafe { bitmap.add(1) };
            }
        }
    }
}

/// `ReadHeightmapBMP`: reads the heightmap and/or size of the heightmap from a BMP file.
/// Without `want_map` only the size of the BMP is read, otherwise a map with greyscale
/// pixels is allocated and returned with it.
#[allow(unsafe_code)]
fn read_heightmap_bmp(input: &Input, want_map: bool) -> Option<Image> {
    let mut bmp = Bmp {
        width: 0,
        height: 0,
        palette_size: 0,
        palette: std::ptr::null(),
        palette_len: 0,
        bitmap: std::ptr::null(),
        bpp: 0,
    };
    match (input.bmp_header)(input.context, &raw mut bmp) {
        DECODE_OK => {}
        DECODE_NOT_FOUND => {
            show_error(STR_ERROR_BMPMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
            return None;
        }
        _ => {
            show_error(STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE);
            (input.finish)(input.context);
            return None;
        }
    }

    if !is_valid_heightmap_dimension(bmp.width as usize, bmp.height as usize) {
        show_error(STR_ERROR_BMPMAP, STR_ERROR_HEIGHTMAP_TOO_LARGE);
        (input.finish)(input.context);
        return None;
    }

    let mut map = Vec::new();
    if want_map {
        if !(input.bmp_bitmap)(input.context, &raw mut bmp) {
            show_error(STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE);
            (input.finish)(input.context);
            return None;
        }

        map.resize(bmp.width as usize * bmp.height as usize, 0);
        // SAFETY: `BmpData` stays live until `finish` below.
        unsafe { read_heightmap_bmp_image_data(&mut map, &bmp) };
    }

    (input.finish)(input.context);
    Some(Image {
        width: bmp.width,
        height: bmp.height,
        map,
    })
}

/// `ReadHeightMap`: reads the heightmap with the correct file reader. `dft` is the type of
/// image file; `want_map` asks for the loaded block of image data beside the length and
/// height of the image. `None` where loading was not successful.
pub(crate) fn read_height_map(
    input: &Input,
    dft: DetailedFileType,
    want_map: bool,
) -> Option<Image> {
    match dft {
        // WITH_PNG: without libpng the decoder's `png` step is the original's `NOT_REACHED()`.
        DetailedFileType::DFT_HEIGHTMAP_PNG => read_heightmap_png(input, want_map),
        DetailedFileType::DFT_HEIGHTMAP_BMP => read_heightmap_bmp(input, want_map),
        _ => crate::services_assert::not_reached(),
    }
}

/// `GetHeightmapDimensions`: get the dimensions of a heightmap of type `dft`. `None` if
/// loading of the image failed.
pub(crate) fn get_heightmap_dimensions(input: &Input, dft: DetailedFileType) -> Option<(u32, u32)> {
    read_height_map(input, dft, false).map(|image| (image.width, image.height))
}

/// Export of `GetHeightmapDimensions` for its C++ facade, which writes the dimensions only
/// on success.
///
/// # Safety
/// A live native input for one synchronous read and writable outputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_heightmap_dimensions_abi(
    input: *const Input,
    dft: u8,
    x: *mut u32,
    y: *mut u32,
) -> u8 {
    // SAFETY: The caller's contract.
    let Some((width, height)) = get_heightmap_dimensions(unsafe { &*input }, DetailedFileType(dft))
    else {
        return u8::from(false);
    };
    // SAFETY: The caller's contract.
    unsafe {
        *x = width;
        *y = height;
    }
    u8::from(true)
}

crate::abi::layouts! {
    fn abi_layout;
    "Colour" ["landscape"] => crate::gfx_type::Colour { r, g, b, a, };
    "OpenTTDHeightmapPng" ["landscape"] => Png { width, height, rows, palette, palette_size, channels, bit_depth, has_palette, };
    "OpenTTDHeightmapBmp" ["landscape"] => Bmp { width, height, palette_size, palette, palette_len, bitmap, bpp, };
    "OpenTTDHeightmapInput" ["landscape"] => Input { context, source, png, bmp_header, bmp_bitmap, finish, };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_limits_and_greyscale_follow_the_original() {
        assert!(is_valid_heightmap_dimension(1, 1));
        assert!(is_valid_heightmap_dimension(8192, 8192));
        assert!(!is_valid_heightmap_dimension(8193, 1));
        assert!(!is_valid_heightmap_dimension(0, 5));
        assert!(!is_valid_heightmap_dimension(5, 0));
        assert!(!is_valid_heightmap_dimension(1, 8193));
        for (rgb, grey) in [
            ([0, 0, 0], 0),
            ([255, 255, 255], 255),
            ([255, 0, 0], 76),
            ([0, 255, 0], 149),
            ([0, 0, 255], 29),
        ] {
            assert_eq!(rgb_to_greyscale(rgb[0], rgb[1], rgb[2]), grey);
        }
    }
}
