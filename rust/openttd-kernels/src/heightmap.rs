/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Reading heightmap images (`heightmap.cpp` and `heightmap.h`): the format dispatch, the
//! dimension limits and the conversion of each image to greyscale.
use crate::bmp::{BmpInfo, bmp_read_bitmap, bmp_read_header};
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::{DetailedFileType, Subdirectory};
use crate::map_type::MAX_MAP_SIZE;
#[cfg(feature = "zlib")]
use crate::png::read as png;
use crate::random_access_file_type::RandomAccessFile;
#[cfg(feature = "zlib")]
use crate::stdio::FileHandle;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::{
    STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE, STR_ERROR_HEIGHTMAP_TOO_LARGE,
    STR_ERROR_PNGMAP_FILE_NOT_FOUND,
};
#[cfg(feature = "zlib")]
use crate::table::strings::{STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_MISC};

/// Order of these enums has to be the same as in `lang/english.txt`.
/// Otherwise you will get inconsistent behaviour. Retains every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeightmapRotation(u8);
crate::enum_type::impl_underlying!(HeightmapRotation, u8; from_underlying, to_underlying);
impl HeightmapRotation {
    /// Rotate the map counter clockwise 45 degrees.
    pub const HM_COUNTER_CLOCKWISE: Self = Self(0);
    /// Rotate the map clockwise 45 degrees.
    pub const HM_CLOCKWISE: Self = Self(1);
}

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
fn is_valid_heightmap_dimension(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= u64::from(MAX_HEIGHTMAP_SIZE_PIXELS)
        && width > 0
        && width <= MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS
        && height > 0
        && height <= MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS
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
        CompanyID::Invalid,
    );
}

/// The greyscale of a palette's colours. `None` where the palette is one of 16 colours that are
/// not all grey, which has [`heights_of_16`].
fn grey_of(palette: &[[u8; 3]]) -> Option<[u8; 256]> {
    let mut gray_palette = [0; 256];
    let mut all_gray = true;
    for (gray, &[red, green, blue]) in gray_palette.iter_mut().zip(palette) {
        all_gray &= red == green && red == blue;
        *gray = rgb_to_greyscale(red, green, blue);
    }
    (palette.len() != 16 || all_gray).then_some(gray_palette)
}

/// For a non-gray palette of size 16 we assume that the order of the palette determines the
/// height; the first entry is the sea (level 0), the second one level 1, etc.
fn heights_of_16() -> [u8; 256] {
    let mut heights = [0; 256];
    for (level, height) in (0..16).zip(&mut heights) {
        *height = 16 * level;
    }
    heights
}

/// `ReadHeightmapPNGImageData`: the PNG Heightmap loader.
#[cfg(feature = "zlib")]
fn read_heightmap_png_image_data(image: png::Image) -> Vec<u8> {
    // Get palette and convert it to greyscale
    if let Some(palette) = &image.palette {
        let gray_palette = grey_of(palette).unwrap_or_else(heights_of_16);
        return convert_indices(&image.samples, &gray_palette);
    }

    // Read the raw image data and convert in 8-bit greyscale
    if image.channels == 3 {
        convert_colours(&image.samples)
    } else {
        image.samples
    }
}

/// The greyscale of pixels that index a palette.
fn convert_indices(indices: &[u8], gray_palette: &[u8; 256]) -> Vec<u8> {
    indices
        .iter()
        .map(|&index| gray_palette[usize::from(index)])
        .collect()
}

/// The greyscale of pixels of red, green and blue.
fn convert_colours(pixels: &[u8]) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks::<3>();
    pixels
        .iter()
        .map(|&[red, green, blue]| rgb_to_greyscale(red, green, blue))
        .collect()
}

/// `ReadHeightmapPNG`: reads the heightmap and/or size of the heightmap from a PNG file.
/// Without `want_map` only the size of the PNG is read, otherwise a map with greyscale
/// pixels is allocated and returned with it.
#[cfg(feature = "zlib")]
fn read_heightmap_png_file(mut file: FileHandle, want_map: bool) -> Option<Image> {
    // Read image, without alpha or 16-bit samples
    // (result is either 8-bit indexed/greyscale or 24-bit RGB). Those of an image that is refused
    // below are not kept.
    let wanted = |width, height| want_map && is_valid_heightmap_dimension(width, height);
    let Ok(image) = png::read(&mut file, wanted) else {
        show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_MISC);
        return None;
    };

    // The original's error about a wrong colour-depth, STR_ERROR_PNGMAP_IMAGE_TYPE, needs samples
    // that do not have 8 bits, of which the reader leaves none.

    if !is_valid_heightmap_dimension(image.width, image.height) {
        show_error(STR_ERROR_PNGMAP, STR_ERROR_HEIGHTMAP_TOO_LARGE);
        return None;
    }

    Some(Image {
        width: image.width,
        height: image.height,
        map: if want_map {
            read_heightmap_png_image_data(image)
        } else {
            Vec::new()
        },
    })
}

#[cfg(feature = "zlib")]
fn read_heightmap_png(filename: &[u8], want_map: bool) -> Option<Image> {
    let Some(file) = fio_fopen_file(filename, b"rb", Subdirectory::HEIGHTMAP_DIR, None) else {
        show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
        return None;
    };
    read_heightmap_png_file(file, want_map)
}

/// `ReadHeightmapBMPImageData`: the BMP Heightmap loader.
fn read_heightmap_bmp_image_data(info: &BmpInfo, palette: &[[u8; 3]], bitmap: &[u8]) -> Vec<u8> {
    // Read the raw image data and convert in 8-bit greyscale
    if info.bpp == 24 {
        return convert_colours(bitmap);
    }

    let gray_palette = if palette.len() == 2 {
        // For a palette of size 2 we assume that the order of the palette determines the height;
        // the first entry is the sea (level 0), the second one is the land (level 1)
        let mut gray_palette = [0; 256];
        gray_palette[1] = 16;
        gray_palette
    } else {
        grey_of(palette).unwrap_or_else(heights_of_16)
    };
    convert_indices(bitmap, &gray_palette)
}

/// `ReadHeightmapBMP`: reads the heightmap and/or size of the heightmap from a BMP file.
/// Without `want_map` only the size of the BMP is read, otherwise a map with greyscale
/// pixels is allocated and returned with it.
fn open_heightmap_bmp(filename: &[u8]) -> Option<RandomAccessFile> {
    // The original opens the file here to see whether it is there, and reads it through another.
    let _f = fio_fopen_file(filename, b"rb", Subdirectory::HEIGHTMAP_DIR, None)?;
    Some(RandomAccessFile::open(
        filename,
        Subdirectory::HEIGHTMAP_DIR,
    ))
}

fn read_heightmap_bmp_file(mut file: RandomAccessFile, want_map: bool) -> Option<Image> {
    let Some((info, palette)) = bmp_read_header(&mut file) else {
        show_error(STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE);
        return None;
    };

    if !is_valid_heightmap_dimension(info.width, info.height) {
        show_error(STR_ERROR_BMPMAP, STR_ERROR_HEIGHTMAP_TOO_LARGE);
        return None;
    }

    let mut map = Vec::new();
    if want_map {
        let Some(bitmap) = bmp_read_bitmap(&mut file, &info) else {
            show_error(STR_ERROR_BMPMAP, STR_ERROR_BMPMAP_IMAGE_TYPE);
            return None;
        };
        map = read_heightmap_bmp_image_data(&info, &palette, &bitmap);
    }

    Some(Image {
        width: info.width,
        height: info.height,
        map,
    })
}

fn read_heightmap_bmp(filename: &[u8], want_map: bool) -> Option<Image> {
    let Some(file) = open_heightmap_bmp(filename) else {
        show_error(STR_ERROR_BMPMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
        return None;
    };
    read_heightmap_bmp_file(file, want_map)
}

/// `ReadHeightMap`: reads the heightmap with the correct file reader. `dft` is the type of
/// image file; `want_map` asks for the loaded block of image data beside the length and
/// height of the image. `None` where loading was not successful.
pub(crate) fn read_height_map(
    dft: DetailedFileType,
    filename: &[u8],
    want_map: bool,
) -> Option<Image> {
    match dft {
        #[cfg(feature = "zlib")]
        DetailedFileType::DFT_HEIGHTMAP_PNG => read_heightmap_png(filename, want_map),
        DetailedFileType::DFT_HEIGHTMAP_BMP => read_heightmap_bmp(filename, want_map),
        _ => crate::services_assert::not_reached(),
    }
}

/// `GetHeightmapDimensions`: get the dimensions of a heightmap of type `dft`. `None` if
/// loading of the image failed.
#[must_use]
pub(crate) fn get_heightmap_dimensions(
    dft: DetailedFileType,
    filename: &[u8],
) -> Option<(u32, u32)> {
    read_height_map(dft, filename, false).map(|image| (image.width, image.height))
}

/// `GetHeightmapDimensions(_file_to_saveload.ftype.detailed, _file_to_saveload.name)`: opens the
/// file while borrowing `_file_to_saveload`, then decodes and reports any error after the borrow
/// ends.
#[must_use]
pub fn file_to_saveload_heightmap_dimensions() -> Option<(u32, u32)> {
    let dft = crate::saveload::control::file_to_saveload(|file| file.ftype.detailed);
    let image = match dft {
        #[cfg(feature = "zlib")]
        DetailedFileType::DFT_HEIGHTMAP_PNG => {
            let file = crate::saveload::control::file_to_saveload(|file| {
                fio_fopen_file(
                    file.name.as_slice(),
                    b"rb",
                    Subdirectory::HEIGHTMAP_DIR,
                    None,
                )
            });
            if let Some(file) = file {
                read_heightmap_png_file(file, false)
            } else {
                show_error(STR_ERROR_PNGMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
                None
            }
        }
        DetailedFileType::DFT_HEIGHTMAP_BMP => {
            let file = crate::saveload::control::file_to_saveload(|file| {
                open_heightmap_bmp(file.name.as_slice())
            });
            if let Some(file) = file {
                read_heightmap_bmp_file(file, false)
            } else {
                show_error(STR_ERROR_BMPMAP, STR_ERROR_PNGMAP_FILE_NOT_FOUND);
                None
            }
        }
        _ => crate::services_assert::not_reached(),
    };
    image.map(|image| (image.width, image.height))
}

/// Export of `GetHeightmapDimensions` for its C++ facade, which writes the dimensions only
/// on success.
///
/// # Safety
/// `filename` views live bytes, and the outputs are writable.
#[expect(unsafe_code, reason = "a C ABI export with two outputs")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_heightmap_dimensions(
    dft: u8,
    filename: crate::services::ByteSpan,
    x: *mut u32,
    y: *mut u32,
) -> u8 {
    // SAFETY: This function's contract.
    let filename = unsafe { filename.bytes() };
    let Some((width, height)) =
        get_heightmap_dimensions(DetailedFileType::from_underlying(dft), filename)
    else {
        return u8::from(false);
    };
    // SAFETY: This function's contract.
    unsafe {
        x.write(width);
        y.write(height);
    }
    u8::from(true)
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

    /// The console, which the scenario reads, joins the summary and the detail.
    #[test]
    fn a_missing_file_is_an_error_with_a_summary_and_a_detail() {
        use crate::news_func::testing::{encoded, error_message, take};
        take();
        let missing = b"generation-missing";
        let types = [
            (DetailedFileType::DFT_HEIGHTMAP_BMP, STR_ERROR_BMPMAP),
            #[cfg(feature = "zlib")]
            (DetailedFileType::DFT_HEIGHTMAP_PNG, STR_ERROR_PNGMAP),
        ];
        for (dft, summary) in types {
            assert_eq!(get_heightmap_dimensions(dft, missing), None);
            let detail = encoded(STR_ERROR_PNGMAP_FILE_NOT_FOUND.base(), &[]);
            let wl = WarningLevel::WL_ERROR.to_underlying();
            let error = error_message(encoded(summary.base(), &[]), detail, wl);
            assert_eq!(take(), [error]);
        }
    }
}
