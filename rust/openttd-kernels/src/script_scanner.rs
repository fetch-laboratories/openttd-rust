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
//! change only in a rescan.
//!
//! Every entry runs under the game-state mutex or during a scan, which holds it. The only
//! callback that reaches back is `info_delete`, whose shell destructor frees its record: no
//! reference into the registry or a record is live across it.

use std::ffi::c_void;

use crate::debug::{Bytes, debug};
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::script_info::{Info, ScriptInfo, ScriptInfoKind};
use crate::services::ByteSpan;
use crate::tcp_content_type::ContentInfo;

/// `MD5Hash`.
pub type MD5Hash = [u8; 16];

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
        /// `AIScannerInfo::info_dummy`: the dummy AI, owned here, or null.
        pub info_dummy: *mut ScriptInfo => class,
    }
}

/// The native leaves the registry calls.
#[repr(C)]
pub struct Services {
    /// The shared table. Only [`Services::shared`] dereferences it.
    pub shared: *const crate::services::Services,
    /// `delete info`: destroy a script's shell, which frees its record.
    pub info_delete: extern "C" fn(*mut ScriptInfo),
    /// `ScriptFileChecksumCreator` over a script's files in `dir`: those in its tar, or the
    /// `.nut` files of its main script's directory, XORed into `md5sum`.
    pub script_checksum: extern "C" fn(Subdirectory, ByteSpan, ByteSpan, *mut MD5Hash),
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptScannerServices" ["probe"] => Services {
        shared,
        info_delete,
        script_checksum,
    };
}
impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: C++ fills the field with the process-lifetime shared table.
        unsafe { &*self.shared }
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
    /// `GetDirectory`: the directory the scanner scans in.
    #[must_use]
    pub const fn directory(self) -> Subdirectory {
        match self {
            Self::AI_INFO => Subdirectory::AI_DIR,
            Self::AI_LIBRARY => Subdirectory::AI_LIBRARY_DIR,
            Self::GAME_INFO => Subdirectory::GAME_DIR,
            _ => Subdirectory::GAME_LIBRARY_DIR,
        }
    }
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
    fn script_name(&self, info: &Info) -> Vec<u8> {
        match self.kind {
            ScriptInfoKind::AI_INFO => crate::ai_scanner::info_script_name(info),
            ScriptInfoKind::GAME_INFO => crate::game_scanner::info_script_name(info),
            ScriptInfoKind::AI_LIBRARY => crate::ai_scanner::library_script_name(info),
            _ => crate::game_scanner::library_script_name(info),
        }
    }

    /// `ScriptScanner::Reset`: reset all allocated lists. The name lists are empty before
    /// the first script is destroyed, and the scripts go in registration order.
    pub fn reset(&mut self, s: &Services) {
        self.info_list = NativeVec::new();
        self.info_single_list = NativeVec::new();
        let scripts = std::mem::take(&mut self.info_vector);
        for &shell in scripts.iter() {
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
        // SAFETY: The caller's contract; the borrow ends before the record is published.
        let record = unsafe { &*info };
        let script_original_name = self.script_name(record);
        let script_name = with_version(&script_original_name, record.version);

        /* Check if GetShortName follows the rules */
        if record.short_name.len() != 4 {
            debug!(
                script,
                0,
                "The script '{}' returned a string from GetShortName() which is not four characters. Unable to load the script.",
                Bytes(record.name.as_slice())
            );
            return false;
        }

        let position = match find(&self.info_list, &script_name) {
            Err(position) => position,
            Ok(index) => {
                /* This script was already registered */
                // SAFETY: Each entry points at a live record the registry owns.
                let existing = unsafe { &*self.info_list[index].info };
                let same = if cfg!(windows) {
                    /* Windows doesn't care about the case */
                    crate::byte_strings::native_str_equals_ignore_case(
                        &existing.main_script,
                        &record.main_script,
                    )
                } else {
                    existing.main_script.as_slice() == record.main_script.as_slice()
                };
                if same {
                    return false;
                }

                debug!(
                    script,
                    1, "Registering two scripts with the same name and version"
                );
                debug!(script, 1, "  1: {}", Bytes(existing.main_script.as_slice()));
                debug!(script, 1, "  2: {}", Bytes(record.main_script.as_slice()));
                debug!(script, 1, "The first is taking precedence.");

                return false;
            }
        };

        let developer_only = record.is_developer_only();
        let version = record.version;
        self.info_vector.push(record.shell);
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
        for item in list.iter() {
            // SAFETY: Each entry points at a live record the registry owns.
            let i = unsafe { &*item.info };
            /* `{:>10}` pads by fmt's width estimate of the name. */
            let width = compute_width(&i.name);
            for _ in width..10 {
                append(b" ");
            }
            append(&i.name);
            append(b" (v");
            append(i.version.to_string().as_bytes());
            append(b"): ");
            append(&i.description);
            append(b"\n");
        }
        append(b"\n");
    }

    /// `ScriptScanner::HasScript` and `FindMainScript`: the first script in the list order
    /// that matches `ci`.
    fn find_same_script(&self, s: &Services, ci: &ContentInfo, md5sum: bool) -> Option<&Info> {
        self.info_list.iter().find_map(|item| {
            // SAFETY: Each entry points at a live record the registry owns, and the
            // checksum leaf reaches no registry or record.
            #[allow(unsafe_code, reason = "reads a record the registry owns")]
            let info = unsafe { &*item.info };
            is_same_script(s, ci, md5sum, info, self.kind.directory()).then_some(info)
        })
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

/// `IsSameScript`: whether `info` is the script `ci` describes, by its short name's ID and,
/// when `md5sum` is set, its files' checksum.
fn is_same_script(
    s: &Services,
    ci: &ContentInfo,
    md5sum: bool,
    info: &Info,
    dir: Subdirectory,
) -> bool {
    let mut id: u32 = 0;
    let str = &info.short_name[..info.short_name.len().min(4)];
    for (j, &byte) in str.iter().enumerate() {
        id |= u32::from(byte) << (8 * j);
    }

    if id != ci.unique_id {
        return false;
    }
    if !md5sum {
        return true;
    }

    let mut checksum = MD5Hash::default();
    (s.script_checksum)(
        dir,
        ByteSpan::of(&info.tar_file),
        ByteSpan::of(&info.main_script),
        &raw mut checksum,
    );
    ci.md5sum == checksum
}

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
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_scanner_new(kind: u8) -> *mut Registry {
    Box::into_raw(Box::new(Registry::new(ScriptInfoKind::from_base(kind))))
}

/// The shell's release of its registry, after its destructors emptied it.
///
/// # Safety
/// The shell transfers its sole live allocation at destruction.
#[allow(unsafe_code, reason = "the exported symbol and the shell's allocation")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_free(registry: *mut Registry) {
    // SAFETY: The caller's contract.
    drop(unsafe { Box::from_raw(registry) });
}

/// [`Registry::reset`] for `ScriptScanner::Reset`.
///
/// # Safety
/// `registry` is the shell's live registry.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_reset(registry: *mut Registry, s: &Services) {
    // SAFETY: The caller's contract; the leaf reaches no registry.
    unsafe { (*registry).reset(s) };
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
    info: *mut ScriptInfo,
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
/// characteristics as `ci`.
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
) -> u8 {
    // SAFETY: The caller's contract; the checksum leaf reaches neither.
    u8::from(unsafe { (*registry).find_same_script(s, &*ci, md5sum) }.is_some())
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
) -> *const Info {
    // SAFETY: The caller's contract; the checksum leaf reaches neither.
    unsafe { (*registry).find_same_script(s, &*ci, md5sum) }
        .map_or(std::ptr::null(), std::ptr::from_ref)
}

/// `AIScannerInfo::FindInfo` and `GameScannerInfo::FindInfo`: the shell of the script
/// matching `name` and `version`, or null.
///
/// # Safety
/// `registry` is the shell's live registry and `name` readable for the call.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_find_info(
    registry: *const Registry,
    name: ByteSpan,
    version: i32,
    force_exact_match: bool,
) -> *mut ScriptInfo {
    // SAFETY: The caller's contract.
    let info = unsafe { (*registry).find_info(name.bytes(), version, force_exact_match) };
    shell(info)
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

/// `AIScannerInfo::SelectRandomAI`: the shell of a random AI, or of the dummy.
///
/// # Safety
/// `registry` is the AI info scanner's live registry.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_select_random_ai(
    registry: *const Registry,
) -> *mut ScriptInfo {
    // SAFETY: The caller's contract.
    unsafe { crate::ai_scanner::select_random_ai(&*registry) }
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
pub(crate) mod tests;
