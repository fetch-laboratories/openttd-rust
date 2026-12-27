/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! PNG screenshot provider (`screenshot_png.cpp`).

use crate::base_media_base::Set as _;
use crate::base_media_graphics::GraphicsSet;
use crate::company::CompanyRef;
use crate::debug::{Bytes, debug, format};
use crate::gfx_type::Colour;
use crate::math::clamp_u;
use crate::openttd::GameMode;
use crate::png::write::{Encoder, Error, Texts};
use crate::raw_field::read_field;
use crate::screenshot::{Draw, LineBuffer, Picture};
use crate::services::Services as Shared;
use crate::stdio::FileHandle;

/// The text about the game that a picture has, so that it is more useful for debugging and
/// archival purposes.
#[expect(unsafe_code, reason = "reads the live configs and AI infos in place")]
fn describe_game(shared: &Shared) -> Vec<u8> {
    let mut message = Vec::with_capacity(1024);
    let mut add = |line: std::fmt::Arguments<'_>| message.extend_from_slice(&format(line));

    let set = GraphicsSet::media()
        .used_base_set()
        .expect("the game has a graphics set");
    let version: Vec<String> = set.version.iter().map(u32::to_string).collect();
    add(format_args!(
        "Graphics set: {} ({})\n",
        Bytes(&set.name),
        version.join(".")
    ));
    add(format_args!("NewGRFs:\n"));
    if crate::session::game_mode() != GameMode::GM_MENU {
        // SAFETY: The game-state mutex is held: the list and its configs are live, and nothing
        // here changes them.
        for &c in unsafe { &*crate::newgrf_config::grfconfig() } {
            // SAFETY: As above.
            let c = unsafe { &*c };
            let md5sum = crate::byte_strings::array_as_hex(&c.ident.md5sum);
            add(format_args!(
                "{:08X} {} {}\n",
                c.ident.grfid.swap_bytes(),
                Bytes(&md5sum),
                Bytes(&c.filename)
            ));
        }
    }
    add(format_args!("\nCompanies:\n"));
    for c in crate::company_base::iterate(shared, 0) {
        let index = CompanyRef(c).index();
        let info = crate::ai::get_info(index);
        if info.is_null() {
            add(format_args!("{:2}: Human\n", index.base()));
        } else {
            let version = read_field!(info, version);
            // SAFETY: As above; the borrow ends with the statement.
            let name = unsafe { &(*info).name };
            add(format_args!(
                "{:2}: {} (v{version})\n",
                index.base(),
                Bytes(name)
            ));
        }
    }
    message
}

/// Store a row of the blitter's pixels as red, green and blue.
fn store_colours(row: &mut [u8], pixels: &[Colour]) {
    for (stored, pixel) in row.as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
        *stored = [pixel.r, pixel.g, pixel.b];
    }
}

/// `ScreenshotProvider_Png::MakeImage`.
pub(crate) fn make_image(name: &[u8], draw: Draw<'_>, picture: &Picture) -> bool {
    // only implemented for 8bit and 32bit images so far.
    if picture.pixelformat != 8 && picture.pixelformat != 32 {
        return false;
    }

    let Some(mut file) = FileHandle::open(name, b"wb") else {
        return false;
    };
    match write_image(&mut file, name, draw, picture) {
        Ok(()) => true,
        Err(message) => {
            debug!(misc, 0, "[libpng] error: {message} - {}", Bytes(name));
            false
        }
    }
}

/// Write the picture to the open file.
fn write_image(
    file: &mut FileHandle,
    name: &[u8],
    draw: Draw<'_>,
    picture: &Picture,
) -> Result<(), Error> {
    let (w, h) = (picture.width, picture.height);
    let shared = crate::services_assert::shared();
    let palette = (picture.pixelformat == 8).then(|| picture.palette.map(|c| [c.r, c.g, c.b]));
    let texts = Texts {
        software: crate::rev::revision(shared).revision(),
        description: &describe_game(shared),
    };
    let warn = |message: &str| {
        debug!(misc, 1, "[libpng] warning: {message} - {}", Bytes(name));
    };
    let mut encoder = Encoder::new(file, (w, h), palette.as_ref(), &texts, warn)?;

    // use by default 64k temp memory
    let maxlines = clamp_u(65536 / w, 16, 128);

    // now generate the bitmap bits
    let mut buff = LineBuffer::new(w, maxlines, picture.pixelformat); // by default generate 128 lines at a time.

    let mut y = 0;
    while y != h {
        // determine # lines to write
        let n = (h - y).min(maxlines);

        // render the pixels into the buffer
        buff.draw(draw, y, w, n);
        y += n;

        // write them to png
        for i in 0..n {
            if picture.pixelformat == 8 {
                encoder.write_row(|row| row.copy_from_slice(buff.line(i)))?;
            } else {
                encoder.write_row(|row| store_colours(row, buff.colours(i)))?;
            }
        }
    }

    encoder.finish()
}
