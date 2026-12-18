/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_scanner.cpp`: the registry of the scripts a scanner found.
//!
//! Each native `ScriptScanner` shell holds one [`Registry`] from its construction to its
//! destruction. The registry owns the scripts' shells in registration order (`info_vector`)
//! and keeps two name lists, sorted as `CaseInsensitiveComparator` sorts the original's
//! `std::map`s, whose entries point at the shells' records. The native GUI and settings read
//! the lists in place; a list's address is fixed for the scanner's life, and its contents
//! change only in a rescan. A process-wide slot per kind also holds each registry for its
//! life, so the configurations find their scanner as `AI::FindInfo` and `Game::FindInfo`
//! do.
//!
//! Every entry runs under the game-state mutex or during a scan, which holds it. The only
//! callback that reaches back is `info_delete`, whose shell destructor frees its record: no
//! reference into the registry or a record is live across it.

use std::ffi::c_void;

use crate::debug::{Bytes, debug};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::md5::{MD5_HASH_BYTES, MD5Hash};
use crate::script_info::{Info, ScriptInfo, ScriptInfoKind};
use crate::services::ByteSpan;
use crate::tcp_content_type::ContentInfo;

crate::abi::shared_records! {
    fn abi_record;
    /// One entry of a `ScriptInfoList`: the key the script is stored under, and its record.
    "OpenTTDScriptListEntry" ["script_info"] => pub struct ListEntry {
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        pub info: *mut Info,
    }
    /// The scripts a `ScriptScanner` registered.
    "OpenTTDScriptScanner" ["script_info"] => pub struct Registry {
        /// The kind of script the scanner registers.
        pub kind: ScriptInfoKind,
        /// The registered scripts' shells, in registration order; the registry owns them.
        pub info_vector: NativeVec<*mut ScriptInfo> => "RustVector<ScriptInfo *>",
        /// The list of all script.
        pub info_list: NativeVec<ListEntry> => "RustVector<OpenTTDScriptListEntry>",
        /// The list of all unique script. The best script (highest version) is shown.
        pub info_single_list: NativeVec<ListEntry> => "RustVector<OpenTTDScriptListEntry>",
        /// `AIScannerInfo::info_dummy`: the dummy AI's record, whose shell is owned here, or
        /// null.
        pub info_dummy: *mut Info,
    }
}

/// Opaque native `ScriptScanner`, the shell of a [`Registry`].
#[derive(Debug)]
pub struct ScriptScanner {
    _private: [u8; 0],
}

/// The native leaves the registry and the AI and Game cores call.
#[derive(Debug)]
#[repr(C)]
pub struct Services {
    /// The shared table. Only [`Services::shared`] dereferences it.
    pub shared: *const crate::services::Services,
    /// `std::make_unique<AIScannerInfo>()` stored in the slot, then its `Initialize`.
    pub ai_scanner_info_new:
        extern "C" fn(*mut crate::script_instance::ScriptUnwind, *mut *mut ScriptScanner) -> bool,
    /// `std::make_unique<AIScannerLibrary>()` stored in the slot, then its `Initialize`.
    pub ai_scanner_library_new:
        extern "C" fn(*mut crate::script_instance::ScriptUnwind, *mut *mut ScriptScanner) -> bool,
    /// `std::make_unique<GameScannerInfo>()` stored in the slot, then its `Initialize`.
    pub game_scanner_info_new:
        extern "C" fn(*mut crate::script_instance::ScriptUnwind, *mut *mut ScriptScanner) -> bool,
    /// `std::make_unique<GameScannerLibrary>()` stored in the slot, then its `Initialize`.
    pub game_scanner_library_new:
        extern "C" fn(*mut crate::script_instance::ScriptUnwind, *mut *mut ScriptScanner) -> bool,
    /// `delete info`: destroy a script's shell, which frees its record.
    pub info_delete: extern "C" fn(*mut ScriptInfo),
    /// `ScriptScanner::RescanDir` of the scanner.
    pub rescan_dir:
        extern "C" fn(*mut crate::script_instance::ScriptUnwind, *mut ScriptScanner) -> bool,
    /// `delete scanner`: destroy a scanner's shell, which frees its registry.
    pub scanner_delete: extern "C" fn(*mut ScriptScanner),
    /// `ScriptFileChecksumCreator` over a script's files in `dir`: those in its tar, or the
    /// `.nut` files of its main script's directory, combined by exclusive or.
    pub script_checksum: extern "C" fn(Subdirectory, ByteSpan, ByteSpan, *mut MD5Hash),
    /// `TarScanner::DoScan(modes)`, a scan of the tar files (`fileio.cpp`, phase 4).
    pub tar_scan: extern "C" fn(crate::fileio_func::TarScannerModes),
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptScannerServices" ["probe"] => Services {
        shared,
        ai_scanner_info_new,
        ai_scanner_library_new,
        game_scanner_info_new,
        game_scanner_library_new,
        info_delete,
        rescan_dir,
        scanner_delete,
        script_checksum,
        tar_scan,
    };
}
impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: C++ fills the field with the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}

/// The registry of each kind's one scanner, by [`ScriptInfoKind`]: `AI::scanner_info`,
/// `Game::scanner_info`, `AI::scanner_library` and `Game::scanner_library`. `AI::Initialize`
/// and `Game::Initialize` construct exactly one scanner of each kind; each registry is here
/// from its allocation to its release, and null otherwise.
static REGISTRIES: GameState<[*mut Registry; 4]> = GameState::new([std::ptr::null_mut(); 4]);

/// The registry of the scanner of `kind`, or null while there is none.
#[expect(unsafe_code, reason = "reads the process-wide scanner registry")]
pub(crate) fn registry(kind: ScriptInfoKind) -> *mut Registry {
    // SAFETY: The static's contract; one read of the slot.
    unsafe { (*REGISTRIES.get())[usize::from(kind.base())] }
}

/// `AI::FindInfo` and `Game::FindInfo`, as the configs call them: the script of the info
/// scanner of `kind` matching `name` and `version`, or null. The original reads the
/// scanner without a check: a configuration changes only while its scanner exists.
#[expect(unsafe_code, reason = "reads the process-wide scanner registry")]
pub(crate) fn find_info(
    kind: ScriptInfoKind,
    name: &[u8],
    version: i32,
    force_exact_match: bool,
) -> *mut Info {
    // SAFETY: The static's contract; the slot is read once, and the registry is live while
    // it is set. No entry changes the registry during the lookup.
    unsafe {
        let registry = (*REGISTRIES.get())[usize::from(kind.base())];
        (*registry).find_info(name, version, force_exact_match)
    }
}

/// `StrCompareIgnoreCase(a, b) < 0` as an ordering: `CaseInsensitiveComparator`.
fn compare(left: &[u8], right: &[u8]) -> std::cmp::Ordering {
    crate::byte_strings::native_str_compare_ignore_case(left, right).cmp(&0)
}

/// `std::map::find` on a list sorted by `CaseInsensitiveComparator`: the index of the entry
/// whose key compares equal to `key`, or where it would be inserted.
fn find(list: &[ListEntry], key: &[u8]) -> Result<usize, usize> {
    list.binary_search_by(|entry| compare(entry.name.as_slice(), key))
}

/// `fmt::format("{}.{}", name, version)`.
pub(crate) fn with_version(name: &[u8], version: i32) -> Vec<u8> {
    let mut key = name.to_vec();
    key.push(b'.');
    key.extend_from_slice(version.to_string().as_bytes());
    key
}

impl ScriptInfoKind {
    /// `GetScannerName`: the type of the script, in plural.
    #[must_use]
    pub const fn scanner_name(self) -> &'static [u8] {
        match self {
            Self::AI_INFO => b"AIs",
            Self::AI_LIBRARY => b"AI Libraries",
            Self::GAME_INFO => b"Game Scripts",
            _ => b"GS Libraries",
        }
    }
}

impl Registry {
    fn new(kind: ScriptInfoKind) -> Self {
        Self {
            kind,
            info_vector: NativeVec::new(),
            info_list: NativeVec::new(),
            info_single_list: NativeVec::new(),
            info_dummy: std::ptr::null_mut(),
        }
    }

    /// `GetScriptName`: the script name how to store the script in memory.
    ///
    /// # Safety
    /// `info` is a live record no other reference reaches during the call.
    #[allow(unsafe_code, reason = "reads the name fields of a live record")]
    unsafe fn script_name(&self, info: *const Info) -> Vec<u8> {
        // SAFETY: The caller's contract; each borrow is one field's, for its call.
        unsafe {
            match self.kind {
                ScriptInfoKind::AI_INFO => crate::ai_scanner::info_script_name(&(*info).name),
                ScriptInfoKind::GAME_INFO => crate::game_scanner::info_script_name(&(*info).name),
                ScriptInfoKind::AI_LIBRARY => crate::ai_scanner::library_script_name(
                    &(*info).category,
                    &(*info).instance_name,
                ),
                _ => crate::game_scanner::library_script_name(
                    &(*info).category,
                    &(*info).instance_name,
                ),
            }
        }
    }

    /// `ScriptScanner::Reset`: reset all allocated lists. The name lists are empty before
    /// the first script is destroyed, and the scripts go in registration order.
    ///
    /// # Safety
    /// `registry` is a live registry no other reference reaches during the call.
    #[allow(
        unsafe_code,
        reason = "ends the registry's borrow before each shell destructor"
    )]
    pub unsafe fn reset(registry: *mut Self, s: &Services) {
        let scripts = {
            // SAFETY: The caller's contract; the borrow ends here, before the first leaf.
            let registry = unsafe { &mut *registry };
            registry.info_list = NativeVec::new();
            registry.info_single_list = NativeVec::new();
            std::mem::take(&mut registry.info_vector)
        };
        for &shell in &scripts {
            (s.info_delete)(shell);
        }
    }

    /// `ScriptScanner::RegisterScript`: register a script to the scanner. Returns whether
    /// the registry took the script; one it refused stays its caller's to destroy.
    ///
    /// # Safety
    /// `info` is the live record of a shell no registry holds.
    #[allow(unsafe_code, reason = "reads the record its native constructor filled")]
    pub unsafe fn register_script(&mut self, s: &Services, info: *mut Info) -> bool {
        // SAFETY (every field read below): The caller's contract; each borrow is one
        // field's, for its statement, and none is live when the record is published.
        let script_original_name = unsafe { self.script_name(info) };
        let version = unsafe { (*info).version };
        let script_name = with_version(&script_original_name, version);

        /* Check if GetShortName follows the rules */
        if unsafe { (*info).short_name.len() } != 4 {
            debug!(
                script,
                0,
                "The script '{}' returned a string from GetShortName() which is not four characters. Unable to load the script.",
                Bytes(unsafe { (*info).name.as_slice() })
            );
            return false;
        }

        let position = match find(&self.info_list, &script_name) {
            Err(position) => position,
            Ok(index) => {
                /* This script was already registered */
                // SAFETY (with the reads below): Each entry points at a live record the
                // registry owns; each borrow is one field's.
                let existing = unsafe { (*self.info_list[index].info).main_script.as_slice() };
                let main_script = unsafe { (*info).main_script.as_slice() };
                let same = if cfg!(windows) {
                    /* Windows doesn't care about the case */
                    crate::byte_strings::native_str_equals_ignore_case(existing, main_script)
                } else {
                    existing == main_script
                };
                if same {
                    return false;
                }

                debug!(
                    script,
                    1, "Registering two scripts with the same name and version"
                );
                debug!(script, 1, "  1: {}", Bytes(existing));
                debug!(script, 1, "  2: {}", Bytes(main_script));
                debug!(script, 1, "The first is taking precedence.");

                return false;
            }
        };

        /* `ScriptInfo::IsDeveloperOnly`: only `GameInfo` overrides the base's false. */
        let developer_only =
            unsafe { (*info).kind == ScriptInfoKind::GAME_INFO && (*info).is_developer_only };
        self.info_vector.push(unsafe { (*info).shell });
        self.info_list.insert(
            position,
            ListEntry {
                name: NativeVec::from_vec(script_name),
                info,
            },
        );

        if !developer_only || s.shared().settings().ai_developer_tools() {
            /* Add the script to the 'unique' script list, where only the highest version
             *  of the script is registered. */
            match find(&self.info_single_list, &script_original_name) {
                Err(index) => self.info_single_list.insert(
                    index,
                    ListEntry {
                        name: NativeVec::from_vec(script_original_name),
                        info,
                    },
                ),
                Ok(index) => {
                    let entry = &mut self.info_single_list[index];
                    // SAFETY: Each entry points at a live record the registry owns.
                    if unsafe { (*entry.info).version } < version {
                        entry.info = info;
                    }
                }
            }
        }
        true
    }

    /// `ScriptScanner::GetConsoleList`: append the list of registered scripts to print on
    /// the console to `output`, piece by piece as `fmt::format_to` writes it.
    ///
    /// # Safety
    /// `output` is a live native `std::string` no other reference reaches during the call.
    #[allow(unsafe_code, reason = "appends to the caller's native string")]
    pub unsafe fn get_console_list(&self, output: *mut c_void, newest_only: bool) {
        // SAFETY: The caller's contract, for every append below.
        let append = |bytes: &[u8]| unsafe { crate::string_services::append(output, bytes) };
        append(b"List of ");
        append(self.kind.scanner_name());
        append(b":\n");
        let list = if newest_only {
            &self.info_single_list
        } else {
            &self.info_list
        };
        for item in list {
            let i = item.info;
            // SAFETY (with the reads below): Each entry points at a live record the registry
            // owns; each borrow is one field's, and appending reaches no record.
            let name = unsafe { (*i).name.as_slice() };
            /* `{:>10}` pads by fmt's width estimate of the name. */
            for _ in compute_width(name)..10 {
                append(b" ");
            }
            append(name);
            append(b" (v");
            /* `{:d}` of an `int`: at most eleven bytes, written in place. */
            let mut digits = [0u8; 11];
            let mut rest = &mut digits[..];
            let _ =
                std::io::Write::write_fmt(&mut rest, format_args!("{}", unsafe { (*i).version }));
            let length = 11 - rest.len();
            append(&digits[..length]);
            append(b"): ");
            append(unsafe { (*i).description.as_slice() });
            append(b"\n");
        }
        append(b"\n");
    }

    /// `ScriptScanner::HasScript` and `FindMainScript`: the first script in the list order
    /// that matches the content `ci` (its ID and checksum), whose files are in the scanner's
    /// directory `dir`, or null.
    fn find_same_script(
        &self,
        s: &Services,
        ci: ContentKey,
        md5sum: bool,
        dir: Subdirectory,
    ) -> *const Info {
        self.info_list
            .iter()
            .find(|item| is_same_script(s, ci, md5sum, item.info, dir))
            .map_or(std::ptr::null(), |item| item.info.cast_const())
    }

    /// `FindInfo`, by the scanner's kind.
    fn find_info(&self, name: &[u8], version: i32, force_exact_match: bool) -> *mut Info {
        if self.kind == ScriptInfoKind::GAME_INFO {
            crate::game_scanner::find_info(self, name, version, force_exact_match)
        } else {
            crate::ai_scanner::find_info(self, name, version, force_exact_match)
        }
    }

    /// `FindLibrary`, by the scanner's kind.
    fn find_library(&self, library: &[u8], version: i32) -> *mut Info {
        if self.kind == ScriptInfoKind::GAME_LIBRARY {
            crate::game_scanner::find_library(self, library, version)
        } else {
            crate::ai_scanner::find_library(self, library, version)
        }
    }

    /// The record stored under `key` in the list of all scripts, or null.
    pub(crate) fn find_exact(&self, key: &[u8]) -> *mut Info {
        find(&self.info_list, key).map_or(std::ptr::null_mut(), |index| self.info_list[index].info)
    }

    /// The record stored under `key` in the unique list, or null.
    pub(crate) fn find_unique(&self, key: &[u8]) -> *mut Info {
        find(&self.info_single_list, key).map_or(std::ptr::null_mut(), |index| {
            self.info_single_list[index].info
        })
    }
}

/// The fields of a `ContentInfo` that `IsSameScript` compares.
#[derive(Clone, Copy)]
pub(crate) struct ContentKey {
    pub unique_id: u32,
    pub md5sum: MD5Hash,
}
impl ContentKey {
    /// The key of a live content record, read field by field.
    ///
    /// # Safety
    /// `ci` points to a live content record.
    #[allow(unsafe_code, reason = "two field-sized loads of the native record")]
    unsafe fn of(ci: *const ContentInfo) -> Self {
        // SAFETY: The caller's contract.
        unsafe {
            Self {
                unique_id: (*ci).unique_id,
                md5sum: (*ci).md5sum,
            }
        }
    }
}

/// `IsSameScript`: whether `info` is the script `ci` describes, by its short name's ID and,
/// when `md5sum` is set, its files' checksum.
#[allow(unsafe_code, reason = "reads the fields of a record the registry owns")]
fn is_same_script(
    s: &Services,
    ci: ContentKey,
    md5sum: bool,
    info: *const Info,
    dir: Subdirectory,
) -> bool {
    // SAFETY (every field read below): `info` is a live record the registry owns; each
    // borrow is one field's, and ends before the checksum leaf, which reaches no record.
    let short_name = unsafe { (*info).short_name.as_slice() };
    let mut id: u32 = 0;
    let str = &short_name[..short_name.len().min(4)];
    for (j, &byte) in str.iter().enumerate() {
        id |= u32::from(byte) << (8 * j);
    }

    if id != ci.unique_id {
        return false;
    }
    if !md5sum {
        return true;
    }

    let mut checksum: MD5Hash = [0; MD5_HASH_BYTES];
    let tar_file = ByteSpan::of(unsafe { (*info).tar_file.as_slice() });
    let main_script = ByteSpan::of(unsafe { (*info).main_script.as_slice() });
    (s.script_checksum)(dir, tar_file, main_script, &raw mut checksum);
    ci.md5sum == checksum
}

// `utf8_decode` and `compute_width` below are translated from `3rdparty/fmt/format.h`:
//
//   Formatting library for C++
//
//   Copyright (c) 2012 - present, Victor Zverovich
//
//   Permission is hereby granted, free of charge, to any person obtaining
//   a copy of this software and associated documentation files (the
//   "Software"), to deal in the Software without restriction, including
//   without limitation the rights to use, copy, modify, merge, publish,
//   distribute, sublicense, and/or sell copies of the Software, and to
//   permit persons to whom the Software is furnished to do so, subject to
//   the following conditions:
//
//   The above copyright notice and this permission notice shall be
//   included in all copies or substantial portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//   EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//   MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//   NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
//   LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
//   OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
//   WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

// A public domain branchless UTF-8 decoder by Christopher Wellons:
// https://github.com/skeeto/branchless-utf8
// Decode the next character from `s`, reporting errors. Since this is a branchless decoder,
// four bytes are read regardless of the actual length of the next character, so the buffer
// must have at least three bytes of zero padding following the end of the data stream. The
// error is non-zero if the parsed character was somehow invalid: invalid byte sequence,
// non-canonical encoding, or a surrogate half. The returned length is a guess on an error,
// but always advances at least one byte.
/// `utf8_decode` (`3rdparty/fmt/format.h`) of the four bytes at `s`: the code point, its
/// error bits and the length to the next character.
fn utf8_decode(s: [u8; 4]) -> (u32, u32, usize) {
    const MASKS: [u32; 5] = [0x00, 0x7f, 0x1f, 0x0f, 0x07];
    const MINS: [u32; 5] = [4_194_304, 0, 128, 2048, 65536];
    const SHIFTC: [u32; 5] = [0, 18, 12, 6, 0];
    const SHIFTE: [u32; 5] = [0, 6, 4, 2, 0];
    const LENGTHS: &[u8; 32] = b"\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\0\0\0\0\0\0\0\0\x02\x02\x02\x02\x03\x03\x04\0";

    let len = usize::from(LENGTHS[usize::from(s[0] >> 3)]);
    // Compute the pointer to the next character early so that the next
    // iteration can start working on the next character.
    let next = len + usize::from(len == 0);

    // Assume a four-byte character and load four bytes. Unused bits are
    // shifted out.
    let mut c = (u32::from(s[0]) & MASKS[len]) << 18;
    c |= (u32::from(s[1]) & 0x3f) << 12;
    c |= (u32::from(s[2]) & 0x3f) << 6;
    c |= u32::from(s[3]) & 0x3f;
    c >>= SHIFTC[len];

    // Accumulate the various error conditions.
    let mut e = u32::from(c < MINS[len]) << 6; // non-canonical encoding
    e |= u32::from((c >> 11) == 0x1b) << 7; // surrogate half?
    e |= u32::from(c > 0x0010_FFFF) << 8; // out of range?
    e |= (u32::from(s[1]) & 0xc0) >> 2;
    e |= (u32::from(s[2]) & 0xc0) >> 4;
    e |= u32::from(s[3]) >> 6;
    e ^= 0x2a; // top two bits of each tail byte correct?
    e >>= SHIFTE[len];

    (c, e, next)
}

/// `compute_width` (`3rdparty/fmt/format.h`): the approximate display width of a UTF-8
/// string, by which `{:>10}` pads. A wide code point counts two columns and each byte of an
/// invalid sequence one.
fn compute_width(s: &[u8]) -> usize {
    let width = |cp: u32| -> usize {
        1 + usize::from(
            cp >= 0x1100
                && (cp <= 0x115f // Hangul Jamo init. consonants
                    || cp == 0x2329 // LEFT-POINTING ANGLE BRACKET
                    || cp == 0x232a // RIGHT-POINTING ANGLE BRACKET
                    // CJK ... Yi except IDEOGRAPHIC HALF FILL SPACE:
                    || (0x2e80..=0xa4cf).contains(&cp) && cp != 0x303f
                    || (0xac00..=0xd7a3).contains(&cp) // Hangul Syllables
                    || (0xf900..=0xfaff).contains(&cp) // CJK Compatibility Ideographs
                    || (0xfe10..=0xfe19).contains(&cp) // Vertical Forms
                    || (0xfe30..=0xfe6f).contains(&cp) // CJK Compatibility Forms
                    || (0xff00..=0xff60).contains(&cp) // Fullwidth Forms
                    || (0xffe0..=0xffe6).contains(&cp) // Fullwidth Forms
                    || (0x20000..=0x2fffd).contains(&cp) // CJK
                    || (0x30000..=0x3fffd).contains(&cp)
                    // Miscellaneous Symbols and Pictographs + Emoticons:
                    || (0x1f300..=0x1f64f).contains(&cp)
                    // Supplemental Symbols and Pictographs:
                    || (0x1f900..=0x1f9ff).contains(&cp)),
        )
    };
    // `for_each_codepoint`: an invalid sequence is `invalid_code_point` and advances one byte.
    let decode = |buf: [u8; 4], count: &mut usize| -> usize {
        let (cp, error, next) = utf8_decode(buf);
        *count += width(if error != 0 { u32::MAX } else { cp });
        if error != 0 { 1 } else { next }
    };
    let mut count = 0;
    let mut p = 0;
    // utf8_decode always reads blocks of 4 chars.
    if s.len() >= 4 {
        while p < s.len() - 4 + 1 {
            p += decode([s[p], s[p + 1], s[p + 2], s[p + 3]], &mut count);
        }
    }
    let left = s.len() - p;
    if left == 0 {
        return count;
    }
    let mut buf = [0u8; 7];
    buf[..left].copy_from_slice(&s[p..]);
    let mut position = 0;
    while position < left {
        position += decode(
            [
                buf[position],
                buf[position + 1],
                buf[position + 2],
                buf[position + 3],
            ],
            &mut count,
        );
    }
    count
}

/// The shell's allocation of its registry.
#[expect(
    unsafe_code,
    reason = "the exported symbol and the process-wide registry slot"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_scanner_new(kind: u8) -> *mut Registry {
    let registry = Box::into_raw(Box::new(Registry::new(ScriptInfoKind::from_base(kind))));
    // SAFETY: The static's contract; one store of the slot.
    unsafe { (*REGISTRIES.get())[usize::from(kind)] = registry };
    registry
}

/// The shell's release of its registry, after its destructors emptied it.
///
/// # Safety
/// The shell transfers its sole live allocation at destruction.
#[allow(unsafe_code, reason = "the exported symbol and the shell's allocation")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_free(registry: *mut Registry) {
    // SAFETY: The caller's contract and the static's; one store of the slot.
    unsafe {
        (*REGISTRIES.get())[usize::from((*registry).kind.base())] = std::ptr::null_mut();
        drop(Box::from_raw(registry));
    }
}

/// [`Registry::reset`] for `ScriptScanner::Reset`.
///
/// # Safety
/// `registry` is the shell's live registry.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_reset(registry: *mut Registry, s: &Services) {
    // SAFETY: The caller's contract; the leaf reaches no registry.
    unsafe { Registry::reset(registry, s) };
}

/// [`Registry::register_script`] for the native constructor frames: whether the registry
/// took the script.
///
/// # Safety
/// As [`Registry::register_script`], and `registry` is the shell's live registry.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_register_script(
    registry: *mut Registry,
    s: &Services,
    info: *mut Info,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(unsafe { (*registry).register_script(s, info) })
}

/// [`crate::ai_scanner::set_dummy_ai`] for `AIScannerInfo::SetDummyAI` and its destructor.
///
/// # Safety
/// `registry` is the shell's live registry and `info` a shell no registry holds, or null.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_set_dummy_ai(
    registry: *mut Registry,
    s: &Services,
    info: *mut Info,
) {
    // SAFETY: The caller's contract.
    unsafe { crate::ai_scanner::set_dummy_ai(registry, s, info) };
}

/// [`Registry::get_console_list`] for `ScriptScanner::GetConsoleList`.
///
/// # Safety
/// `registry` is the shell's live registry and `output` the caller's live `std::string`.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_get_console_list(
    registry: *const Registry,
    output: *mut c_void,
    newest_only: bool,
) {
    // SAFETY: The caller's contract.
    unsafe { (*registry).get_console_list(output, newest_only) };
}

/// `ScriptScanner::HasScript`: check whether we have a script with the exact
/// characteristics as `ci`. `dir` is the shell's `GetDirectory()`.
///
/// # Safety
/// `registry` is the shell's live registry and `ci` a live content record.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_has_script(
    registry: *const Registry,
    s: &Services,
    ci: *const ContentInfo,
    md5sum: bool,
    dir: Subdirectory,
) -> u8 {
    // SAFETY: The caller's contract; the checksum leaf reaches neither.
    u8::from(!unsafe { (*registry).find_same_script(s, ContentKey::of(ci), md5sum, dir) }.is_null())
}

/// `ScriptScanner::FindMainScript`: the record of the first script matching `ci`, whose main
/// script C++ returns, or null.
///
/// # Safety
/// As [`openttd_rust_script_scanner_has_script`].
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_find_main_script(
    registry: *const Registry,
    s: &Services,
    ci: *const ContentInfo,
    md5sum: bool,
    dir: Subdirectory,
) -> *const Info {
    // SAFETY: The caller's contract; the checksum leaf reaches neither.
    unsafe { (*registry).find_same_script(s, ContentKey::of(ci), md5sum, dir) }
}

/// `AIScannerLibrary::FindLibrary` and `GameScannerLibrary::FindLibrary`: the shell of the
/// library `library` at `version`, or null.
///
/// # Safety
/// `registry` is the shell's live registry and `library` readable for the call.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_find_library(
    registry: *const Registry,
    library: ByteSpan,
    version: i32,
) -> *mut ScriptInfo {
    // SAFETY: The caller's contract.
    let info = unsafe { (*registry).find_library(library.bytes(), version) };
    shell(info)
}

/// The shell of a record, or null for none.
#[allow(unsafe_code, reason = "reads a live record's shell")]
fn shell(info: *mut Info) -> *mut ScriptInfo {
    if info.is_null() {
        std::ptr::null_mut()
    } else {
        // SAFETY: A non-null result is a live record the registry owns.
        unsafe { (*info).shell }
    }
}

#[cfg(test)]
mod tests {
    //! The registry's decisions the scenarios cannot observe, against expectations written from
    //! `script_scanner.cpp`, `ai_scanner.cpp` and `game_scanner.cpp`. Shells are distinct
    //! addresses the registry never dereferences; the recording leaves free their records.

    use super::*;
    use crate::company_type::Owner;
    use crate::openttd::GameMode;
    use crate::script_info::{openttd_rust_script_info_free, openttd_rust_script_info_new};
    use std::cell::{Cell, RefCell};

    /// A checksum call: its directory, tar file and main script.
    type ChecksumCall = (Subdirectory, Vec<u8>, Vec<u8>);

    /// A shell `info_delete` destroyed, with the registry's lists' lengths and its dummy at
    /// the call.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Deleted {
        shell: *mut ScriptInfo,
        list: usize,
        single_list: usize,
        dummy: *mut ScriptInfo,
    }

    thread_local! {
        /// The shells `info_delete` destroyed, in order, with what the registry under test
        /// holds at each call.
        static DELETED: RefCell<Vec<Deleted>> = const { RefCell::new(Vec::new()) };
        /// The registry the recording leaf observes.
        static OBSERVED: Cell<*const Registry> = const { Cell::new(std::ptr::null()) };
        /// The records of the shells, freed as a shell destructor frees its own.
        static RECORDS: RefCell<Vec<(*mut ScriptInfo, *mut Info)>> = const { RefCell::new(Vec::new()) };
        /// The checksum the recording leaf returns, and its calls' directories and files.
        static CHECKSUM: Cell<MD5Hash> = const { Cell::new([0; 16]) };
        static CHECKSUMS: RefCell<Vec<ChecksumCall>> = const { RefCell::new(Vec::new()) };
        static DEVELOPER_TOOLS: Cell<bool> = const { Cell::new(false) };
    }

    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    extern "C" fn delete(shell: *mut ScriptInfo) {
        let registry = OBSERVED.get();
        // SAFETY: The test's registry outlives the call, and the registry's own entry holds
        // no borrow of it across this leaf.
        let deleted = unsafe {
            Deleted {
                shell,
                list: (*registry).info_list.len(),
                single_list: (*registry).info_single_list.len(),
                dummy: (*registry)
                    .info_dummy
                    .as_ref()
                    .map_or(std::ptr::null_mut(), |d| d.shell),
            }
        };
        DELETED.with(|d| d.borrow_mut().push(deleted));
        let record = RECORDS.with(|r| {
            let mut records = r.borrow_mut();
            let index = records.iter().position(|&(s, _)| s == shell).unwrap();
            records.remove(index).1
        });
        // SAFETY: The shell's own record, freed once as its destructor would.
        unsafe { openttd_rust_script_info_free(record) };
    }

    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    extern "C" fn checksum(dir: Subdirectory, tar: ByteSpan, main: ByteSpan, out: *mut MD5Hash) {
        // SAFETY: The registry passes live record spans and its own hash.
        unsafe {
            CHECKSUMS.with(|c| {
                c.borrow_mut()
                    .push((dir, tar.bytes().to_vec(), main.bytes().to_vec()));
            });
            *out = CHECKSUM.get();
        }
    }

    /// [`Registry::reset`] of the test's registry, which the recording leaf observes through
    /// the same pointer.
    #[allow(unsafe_code, reason = "the test resets its own registry")]
    fn reset(registry: &mut Registry, s: &Services) {
        let registry: *mut Registry = registry;
        OBSERVED.set(registry);
        // SAFETY: The test's registry, reached through no other reference during the call.
        unsafe { Registry::reset(registry, s) };
    }

    fn services() -> Services {
        use crate::test_tables::{unreachable1, unreachable2};
        let shared = Box::leak(Box::new(crate::services::Services {
            settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                ai_developer_tools: DEVELOPER_TOOLS.with(Cell::as_ptr).cast_const(),
                ..crate::settings_type::SettingAddresses::NULL
            })),
            ..crate::test_tables::SHARED
        }));
        Services {
            shared,
            ai_scanner_info_new: unreachable2,
            ai_scanner_library_new: unreachable2,
            game_scanner_info_new: unreachable2,
            game_scanner_library_new: unreachable2,
            info_delete: delete,
            rescan_dir: unreachable2,
            scanner_delete: unreachable1,
            script_checksum: checksum,
            tar_scan: unreachable1,
        }
    }

    /// A shell address the registry never dereferences.
    fn shell(n: usize) -> *mut ScriptInfo {
        std::ptr::without_provenance_mut(n * 16)
    }

    /// A record of `kind` for shell `n`, filled as a native constructor fills it.
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn script(n: usize, kind: ScriptInfoKind, name: &[u8], version: i32) -> *mut Info {
        let info = openttd_rust_script_info_new(shell(n), kind.base());
        // SAFETY: The record was just allocated and nothing else reaches it.
        unsafe {
            (*info).name = NativeVec::from_vec(name.to_vec());
            (*info).short_name = NativeVec::from_vec(b"TEST".to_vec());
            (*info).version = version;
            (*info).main_script = NativeVec::from_vec(format!("ai/{n}/main.nut").into_bytes());
            (*info).use_as_random = true;
        }
        RECORDS.with(|r| r.borrow_mut().push((shell(n), info)));
        info
    }

    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn names(list: &NativeVec<ListEntry>) -> Vec<(Vec<u8>, *mut ScriptInfo)> {
        list.iter()
            // SAFETY: The entries point at the test's live records.
            .map(|entry| (entry.name.to_vec(), unsafe { (*entry.info).shell }))
            .collect()
    }

    /// Test 4: a developer-only Game Script enters the unique list only with the developer
    /// tools on; both enter the list of all scripts.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn developer_only_scripts_enter_the_unique_list_with_the_tools() {
        let s = services();
        for tools in [false, true] {
            DEVELOPER_TOOLS.set(tools);
            let mut registry = Registry::new(ScriptInfoKind::GAME_INFO);
            let info = script(1, ScriptInfoKind::GAME_INFO, b"Dev", 2);
            // SAFETY: The record is live and unregistered.
            unsafe { (*info).is_developer_only = true };
            // SAFETY: As above.
            assert!(unsafe { registry.register_script(&s, info) });
            assert_eq!(names(&registry.info_list), [(b"Dev.2".to_vec(), shell(1))]);
            let unique = if tools {
                vec![(b"Dev".to_vec(), shell(1))]
            } else {
                vec![]
            };
            assert_eq!(names(&registry.info_single_list), unique);
            reset(&mut registry, &s);
        }
    }

    /// Test 5: the content ID is the short name's first four bytes, little-endian; without
    /// `md5sum` it matches by ID alone, with no checksum; with it the files' checksum decides.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn same_script_by_id_and_checksum() {
        let s = services();
        let info = script(2, ScriptInfoKind::AI_INFO, b"Name", 1);
        // SAFETY: The record is live, and no other reference reaches it.
        unsafe {
            (*info).short_name = NativeVec::from_vec(b"ABCD".to_vec());
            (*info).tar_file = NativeVec::from_vec(b"t.tar".to_vec());
        }
        let mut ci = ContentKey {
            unique_id: 0x4443_4241,
            md5sum: [7; 16],
        };
        CHECKSUMS.with(|c| c.borrow_mut().clear());
        assert!(is_same_script(
            &s,
            ci,
            false,
            info,
            Subdirectory::BASESET_DIR
        ));
        assert!(CHECKSUMS.with(|c| c.borrow().is_empty()));
        CHECKSUM.set([7; 16]);
        assert!(is_same_script(&s, ci, true, info, Subdirectory::NEWGRF_DIR));
        CHECKSUM.set([8; 16]);
        assert!(!is_same_script(
            &s,
            ci,
            true,
            info,
            Subdirectory::NEWGRF_DIR
        ));
        assert_eq!(
            CHECKSUMS.with(|c| c.borrow().clone()),
            vec![
                (
                    Subdirectory::NEWGRF_DIR,
                    b"t.tar".to_vec(),
                    b"ai/2/main.nut".to_vec()
                );
                2
            ]
        );
        ci.unique_id = 0x4443_4242;
        assert!(!is_same_script(
            &s,
            ci,
            false,
            info,
            Subdirectory::BASESET_DIR
        ));
        // A short name of more than four bytes uses its first four.
        // SAFETY: As above.
        unsafe { (*info).short_name = NativeVec::from_vec(b"ABCDE".to_vec()) };
        ci.unique_id = 0x4443_4241;
        assert!(is_same_script(
            &s,
            ci,
            false,
            info,
            Subdirectory::BASESET_DIR
        ));
        RECORDS.with(|r| r.borrow_mut().clear());
        // SAFETY: The record is the test's own.
        unsafe { openttd_rust_script_info_free(info) };
    }

    /// Test 6: in the menu, or with no AI usable as random, the dummy is chosen with no draw.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn random_ai_falls_back_to_the_dummy_without_a_draw() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let s = services();
        let saved_mode = crate::session::game_mode();
        let state = crate::script_object::get_randomizer(Owner::OWNER_NONE);
        // SAFETY: The process-wide state, serialized by the lock.
        let saved_state = unsafe { *state };
        // SAFETY: As above.
        unsafe { (*state).state = [1, 2] };

        let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
        let dummy = script(9, ScriptInfoKind::AI_INFO, b"Dummy", 1);
        registry.info_dummy = dummy;
        let info = script(3, ScriptInfoKind::AI_INFO, b"Plain", 1);
        // SAFETY: The record is live and unregistered.
        unsafe { (*info).use_as_random = false };
        // SAFETY: As above.
        assert!(unsafe { registry.register_script(&s, info) });

        crate::session::set_game_mode(GameMode::GM_MENU);
        assert_eq!(crate::ai_scanner::select_random_ai(&registry), dummy);
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        assert_eq!(crate::ai_scanner::select_random_ai(&registry), dummy);
        // SAFETY: As above.
        assert_eq!(unsafe { (*state).state }, [1, 2], "no draw");

        // Two usable AIs: the draw scales over the two in the unique list's order.
        let second = script(4, ScriptInfoKind::AI_INFO, b"Alpha", 1);
        let third = script(5, ScriptInfoKind::AI_INFO, b"Zulu", 1);
        // SAFETY: As above.
        unsafe {
            assert!(registry.register_script(&s, second));
            assert!(registry.register_script(&s, third));
        }
        // `Randomizer::Next` from [1, 2] gives `rotr(1, 3) - 1` = 0x1FFFFFFF: below half of
        // the range, so the first of the two, Alpha.
        assert_eq!(crate::ai_scanner::select_random_ai(&registry), second);

        let registry_ptr = &raw mut registry;
        OBSERVED.set(registry_ptr);
        // SAFETY: The registry is live; the dummy's deletion frees its record.
        unsafe { crate::ai_scanner::set_dummy_ai(registry_ptr, &s, std::ptr::null_mut()) };
        reset(&mut registry, &s);
        crate::session::set_game_mode(saved_mode);
        // SAFETY: As above.
        unsafe { *state = saved_state };
    }

    /// Test 7: a reset empties both lists before the first script goes and destroys the
    /// scripts in registration order; a new dummy is stored before the old one goes.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn reset_and_dummy_destroy_in_the_original_order() {
        let s = services();
        let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
        DELETED.with(|d| d.borrow_mut().clear());
        for (n, name) in [(10, &b"Zeta"[..]), (11, b"alpha"), (12, b"Mid")] {
            let info = script(n, ScriptInfoKind::AI_INFO, name, 1);
            // SAFETY: The record is live and unregistered.
            assert!(unsafe { registry.register_script(&s, info) });
        }
        // The list is in `CaseInsensitiveComparator` order, not registration order.
        assert_eq!(
            names(&registry.info_list),
            [
                (b"alpha.1".to_vec(), shell(11)),
                (b"Mid.1".to_vec(), shell(12)),
                (b"Zeta.1".to_vec(), shell(10)),
            ]
        );
        reset(&mut registry, &s);
        let deleted = |n| Deleted {
            shell: shell(n),
            list: 0,
            single_list: 0,
            dummy: std::ptr::null_mut(),
        };
        assert_eq!(
            DELETED.with(|d| d.borrow().clone()),
            [deleted(10), deleted(11), deleted(12)]
        );

        DELETED.with(|d| d.borrow_mut().clear());
        let first = script(13, ScriptInfoKind::AI_INFO, b"Dummy", 1);
        let second = script(14, ScriptInfoKind::AI_INFO, b"Dummy", 1);
        let registry_ptr = &raw mut registry;
        OBSERVED.set(registry_ptr);
        // SAFETY: The registry is live, and the shells are no registry's.
        unsafe {
            crate::ai_scanner::set_dummy_ai(registry_ptr, &s, first);
            crate::ai_scanner::set_dummy_ai(registry_ptr, &s, second);
            assert_eq!((*(*registry_ptr).info_dummy).shell, shell(14));
            crate::ai_scanner::set_dummy_ai(registry_ptr, &s, std::ptr::null_mut());
        }
        // Each replaced dummy goes after the new one is stored.
        assert_eq!(
            DELETED.with(|d| d
                .borrow()
                .iter()
                .map(|e| (e.shell, e.dummy))
                .collect::<Vec<_>>()),
            [(shell(13), shell(14)), (shell(14), std::ptr::null_mut())]
        );
    }

    /// Test 8: `FindInfo` returns nothing for an empty list or an empty name, and otherwise
    /// finds the latest, the exact key and the highest loadable version.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn find_info_lookups() {
        let s = services();
        let mut registry = Registry::new(ScriptInfoKind::AI_INFO);
        assert!(registry.find_info(b"Name", -1, false).is_null());
        for (n, version, min) in [(20, 1, 1), (21, 3, 2), (22, 4, 4)] {
            let info = script(n, ScriptInfoKind::AI_INFO, b"Name", version);
            // SAFETY: The record is live and unregistered.
            unsafe { (*info).min_loadable_version = min };
            // SAFETY: As above.
            assert!(unsafe { registry.register_script(&s, info) });
        }
        let found =
            |name: &[u8], version, exact| shell_of(registry.find_info(name, version, exact));
        assert_eq!(found(b"", -1, false), None);
        assert_eq!(
            found(b"name", -1, false),
            Some(shell(22)),
            "the unique list"
        );
        assert_eq!(found(b"NAME", 3, true), Some(shell(21)), "the exact key");
        assert_eq!(found(b"Name", 2, true), None);
        assert_eq!(
            found(b"name", 2, false),
            Some(shell(21)),
            "3 loads 2; 4 does not"
        );
        assert_eq!(found(b"Name", 5, false), None);
        reset(&mut registry, &s);
    }

    /// `GameScannerInfo::FindInfo`'s compatible lookup takes the highest version that can load
    /// the saved one, and `GameScannerLibrary::FindLibrary` finds `category.instance.version`.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn game_lookups() {
        let s = services();
        let mut registry = Registry::new(ScriptInfoKind::GAME_INFO);
        for (n, version, min) in [(30, 1, 1), (31, 3, 2), (32, 4, 4)] {
            let info = script(n, ScriptInfoKind::GAME_INFO, b"Story", version);
            // SAFETY: The record is live and unregistered.
            unsafe { (*info).min_loadable_version = min };
            // SAFETY: As above.
            assert!(unsafe { registry.register_script(&s, info) });
        }
        let found =
            |name: &[u8], version, exact| shell_of(registry.find_info(name, version, exact));
        assert_eq!(
            found(b"story", 2, false),
            Some(shell(31)),
            "3 loads 2; 4 does not"
        );
        assert_eq!(found(b"STORY", 4, false), Some(shell(32)));
        assert_eq!(found(b"Story", 1, true), Some(shell(30)));
        assert_eq!(
            found(b"Story", -1, false),
            Some(shell(32)),
            "the unique list"
        );
        assert_eq!(found(b"Story", 5, false), None);
        reset(&mut registry, &s);

        let mut libraries = Registry::new(ScriptInfoKind::GAME_LIBRARY);
        for (n, version) in [(33, 1), (34, 2)] {
            let info = script(n, ScriptInfoKind::GAME_LIBRARY, b"Queue", version);
            // SAFETY: The record is live and unregistered.
            unsafe {
                (*info).category = NativeVec::from_vec(b"util".to_vec());
                (*info).instance_name = NativeVec::from_vec(b"Fifo".to_vec());
                assert!(libraries.register_script(&s, info));
            }
        }
        assert_eq!(
            names(&libraries.info_list),
            [
                (b"util.Fifo.1".to_vec(), shell(33)),
                (b"util.Fifo.2".to_vec(), shell(34)),
            ]
        );
        assert_eq!(
            shell_of(libraries.find_library(b"util.Fifo", 2)),
            Some(shell(34))
        );
        assert_eq!(
            shell_of(libraries.find_library(b"UTIL.fifo", 1)),
            Some(shell(33))
        );
        assert_eq!(shell_of(libraries.find_library(b"util.Fifo", 3)), None);
        reset(&mut libraries, &s);
    }
    #[allow(
        unsafe_code,
        reason = "the test builds and frees the records and states it passes"
    )]
    fn shell_of(info: *mut Info) -> Option<*mut ScriptInfo> {
        // SAFETY: A non-null result is a live record.
        (!info.is_null()).then(|| unsafe { (*info).shell })
    }

    /// fmt's width estimate: a wide code point counts two, an invalid byte one, and a
    /// truncated sequence at the end one per byte.
    #[test]
    fn width_estimate_follows_fmt() {
        assert_eq!(compute_width(b""), 0);
        assert_eq!(compute_width(b"Plain AI"), 8);
        assert_eq!(compute_width("\u{e9}t\u{e9}".as_bytes()), 3);
        assert_eq!(compute_width("\u{4e2d}\u{6587}".as_bytes()), 4);
        assert_eq!(compute_width(b"ab\xff"), 3);
        assert_eq!(compute_width(b"abcd\xe4\xb8"), 6);
    }
}
