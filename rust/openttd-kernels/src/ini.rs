/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ini.cpp`: writing `*.ini` files.

use crate::debug::{Bytes, debug};
use crate::fileio_func::error_message;
use crate::ini_type::IniLoadFile;
use crate::owned_record::Owned;
use crate::services::ByteSpan;
use crate::stdio::{FileHandle, ottd2fs};

/// The text `IniFile::SaveToDisk` writes, before the runtime translates its line ends.
fn file_text(ini: &IniLoadFile) -> Vec<u8> {
    let mut os = Vec::new();
    for group in ini.groups.iter().map(Owned::get) {
        for text in [&*group.comment, b"[", &group.name, b"]\n"] {
            os.extend_from_slice(text);
        }
        for item in group.items.iter().map(Owned::get) {
            os.extend_from_slice(&item.comment);

            // protect item->name with quotes if needed
            let quote: &[u8] = if item.name.contains(&b' ') || item.name.starts_with(b"[") {
                b"\""
            } else {
                b""
            };
            let value = item.value().unwrap_or_default();
            for text in [quote, &item.name, quote, b" = ", value, b"\n"] {
                os.extend_from_slice(text);
            }
        }
    }
    os.extend_from_slice(&ini.comment);
    os
}

/// Flush the data of the closed file `name` to the disk.
///
/// POSIX (and friends) do not guarantee that when a file is closed it is flushed to the disk. So
/// we manually flush it do disk if we have the APIs to do so. We only need to flush the data as
/// the metadata itself (modification date etc.) is not important to us; only the real data is.
#[cfg(not(windows))]
fn sync_data(name: &[u8]) -> bool {
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .open(ottd2fs(name));
    file.is_ok_and(|file| file.sync_data().is_ok())
}

/// `IniFile::SaveToDisk(filename)`: save the Ini file's data to the disk. Returns whether saving
/// succeeded, which a failed rename does not change.
pub(crate) fn save_to_disk(ini: &IniLoadFile, filename: &[u8]) -> bool {
    // First write the configuration to a (temporary) file and then rename
    // that file. This to prevent that when OpenTTD crashes during the save
    // you end up with a truncated configuration file.
    let file_new = [filename, b".new"].concat();

    let Some(mut os) = FileHandle::open(&file_new, b"w") else {
        return false;
    };
    let text = file_text(ini);
    let written = os.write(&text) == text.len();
    if !os.close() || !written {
        return false;
    }

    #[cfg(not(windows))]
    if !sync_data(&file_new) {
        return false;
    }

    if let Err(error) = std::fs::rename(ottd2fs(&file_new), ottd2fs(filename)) {
        debug!(
            misc,
            0,
            "Renaming {} to {} failed; configuration not saved: {}",
            Bytes(&file_new),
            Bytes(filename),
            error_message(&error)
        );
    }

    true
}

/// `IniFile::SaveToDisk`.
///
/// # Safety
/// `ini` is live, and `filename` is readable for its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's bytes")]
pub unsafe extern "C" fn openttd_rust_ini_file_save_to_disk(
    ini: &IniLoadFile,
    filename: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(save_to_disk(ini, unsafe { filename.bytes() }))
}

#[cfg(test)]
mod tests;
