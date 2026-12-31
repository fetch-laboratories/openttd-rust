/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The files of a text file window (`textfile_gui.cpp`): where the text beside some content lies,
//! and what is in it. The window is in `textfile_gui.rs` of `openttd-gui`.
//!
//! Contract: a language is loaded, whose code names the files, and no other is while one is
//! searched.

use crate::fileio_func::{PATHSEPCHAR, fio_check_file_exists, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::language::get_current_language_iso_code;
use crate::textfile_type::TextfileType;

/// The files' extensions, in the order in which they are searched.
const EXTENSIONS: &[&[u8]] = &[
    b"txt",
    b"md",
    #[cfg(feature = "zlib")]
    b"txt.gz",
    #[cfg(feature = "zlib")]
    b"md.gz",
    #[cfg(feature = "liblzma")]
    b"txt.xz",
    #[cfg(feature = "liblzma")]
    b"md.xz",
];

/// `GetTextfile`: search a textfile file next to the given content. `r#type` is the type of the
/// textfile to search for, `dir` the subdirectory to search in, and `filename` the filename of the
/// content to look for. Returns the path to the textfile, `None` otherwise.
#[expect(unsafe_code, reason = "a borrow of the loaded pack")]
pub(crate) fn get_textfile(
    r#type: TextfileType,
    dir: Subdirectory,
    filename: &[u8],
) -> Option<Vec<u8>> {
    let prefix: &[u8] = match r#type {
        TextfileType::TFT_README => b"readme",
        TextfileType::TFT_CHANGELOG => b"changelog",
        TextfileType::TFT_LICENSE => b"license",
        // Only the generic text file types allowed for this function
        _ => return None,
    };

    let slash = filename.iter().rposition(|&c| c == PATHSEPCHAR)?;
    let base_path = &filename[..=slash];

    // SAFETY: The module's contract; opening a file loads no language.
    let language = unsafe { get_current_language_iso_code() };
    let first_two = &language[..language.len().min(2)];

    let found = |file_path: Vec<u8>| fio_check_file_exists(&file_path, dir).then_some(file_path);
    EXTENSIONS.iter().find_map(|&extension| {
        found([base_path, prefix, b"_", language, b".", extension].concat())
            .or_else(|| found([base_path, prefix, b"_", first_two, b".", extension].concat()))
            .or_else(|| found([base_path, prefix, b".", extension].concat()))
    })
}

/// How a call of a library that decompresses ended.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
enum Outcome {
    /// It goes on.
    Ok,
    /// `Z_BUF_ERROR` and `LZMA_BUF_ERROR`: no progress was possible.
    BufError,
    /// The end of the stream.
    StreamEnd,
    /// Any other error.
    Error,
}

/// The loop of `Gunzip` and `Xunzip`: decompress all of `input` by calls of `code`, which takes
/// the input and output that are left, and returns how much of each it used. When decompressing
/// fails, an empty buffer is returned.
#[cfg(any(feature = "liblzma", feature = "zlib"))]
fn decompress(
    input: &[u8],
    mut code: impl FnMut(&[u8], &mut [u8]) -> (Outcome, usize, usize),
) -> Vec<u8> {
    const BLOCKSIZE: usize = 8192;
    let mut output = Vec::new();
    let (mut read, mut written) = (0, 0);
    loop {
        // When we get here, we're either just starting, or the library is out of output space -
        // allocate more
        output.resize(output.len() + BLOCKSIZE, 0);
        let (outcome, taken, filled) = code(&input[read..], &mut output[written..]);
        read += taken;
        written += filled;
        match outcome {
            Outcome::Ok => {}
            // This just means we need more space
            Outcome::BufError if written == output.len() => {}
            Outcome::StreamEnd => break,
            Outcome::BufError | Outcome::Error => return Vec::new(),
        }
    }
    output.truncate(written);
    output
}

/// `Gunzip`: do an in-memory gunzip operation. This works on a raw deflate stream, or a file with
/// gzip or zlib header. When decompressing fails, an empty buffer is returned.
#[cfg(feature = "zlib")]
fn gunzip(input: &[u8]) -> Vec<u8> {
    use crate::zlib::{Flush, Inflate, MAX_WBITS, Status};

    // window size = 15, add 32 to enable gzip or zlib header processing
    let Ok(mut z) = Inflate::new(MAX_WBITS + 32) else {
        return Vec::new();
    };
    decompress(input, |input, output| {
        let step = z.inflate(input, output, Flush::FINISH);
        let outcome = match step.status {
            Status::OK => Outcome::Ok,
            Status::BUF_ERROR => Outcome::BufError,
            Status::STREAM_END => Outcome::StreamEnd,
            _ => Outcome::Error,
        };
        (outcome, step.read, step.written)
    })
}

/// `Xunzip`: do an in-memory xunzip operation. This works on a .xz or (legacy) .lzma file.
/// When decompressing fails, an empty buffer is returned.
#[cfg(feature = "liblzma")]
fn xunzip(input: &[u8]) -> Vec<u8> {
    use crate::lzma::{Action, CONCATENATED, Decoder, Status};

    let Ok(mut z) = Decoder::new(u64::MAX, CONCATENATED) else {
        return Vec::new();
    };
    decompress(input, |input, output| {
        let step = z.code(input, output, Action::FINISH);
        let outcome = match step.status {
            Status::OK => Outcome::Ok,
            Status::BUF_ERROR => Outcome::BufError,
            Status::STREAM_END => Outcome::StreamEnd,
            _ => Outcome::Error,
        };
        (outcome, step.read, step.written)
    })
}

/// The part of `TextfileWindow::LoadTextfile` that reads: the text in a file, decompressed if its
/// name says so. `None` if there is none.
#[must_use]
pub fn read_textfile(textfile: &[u8], dir: Subdirectory) -> Option<Vec<u8>> {
    // Get text from file
    let mut filesize = 0;
    let mut handle = fio_fopen_file(textfile, b"rb", dir, Some(&mut filesize))?;
    // Early return on empty files.
    let buf = handle.read_text(filesize)?;

    // In-place gunzip
    #[cfg(feature = "zlib")]
    let buf = if textfile.ends_with(b".gz") {
        gunzip(&buf)
    } else {
        buf
    };

    // In-place xunzip
    #[cfg(feature = "liblzma")]
    let buf = if textfile.ends_with(b".xz") {
        xunzip(&buf)
    } else {
        buf
    };

    (!buf.is_empty()).then_some(buf)
}

#[cfg(all(test, feature = "liblzma", feature = "zlib"))]
mod tests;
