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
use std::ops::ControlFlow;

use crate::byte_strings::native_str_equals_ignore_case;
use crate::debug::{Bytes, debug};
use crate::fileio_func::scan::{FileScanner, Scan};
use crate::fileio_func::tar::tar_files;
use crate::fileio_func::{PATHSEPCHAR, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::fmt::compute_width;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::md5::{MD5_HASH_BYTES, MD5Hash, md5_of_file};
use crate::script_info::{Info, ScriptInfo, ScriptInfoKind};
use crate::script_instance::ScriptUnwind;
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

crate::abi::service_table! {
    fn abi_service_table;
    /// The native leaves the registry and the AI and Game cores call.
    "OpenTTDScriptScannerServices" ["script_scanner"] => pub struct Services {
        /// `std::make_unique<AIScannerInfo>()` stored in the slot, then its `Initialize`.
        pub ai_scanner_info_new: extern "C" fn(*mut ScriptUnwind, *mut *mut ScriptScanner) -> u8,
        /// `std::make_unique<AIScannerLibrary>()` stored in the slot, then its `Initialize`.
        pub ai_scanner_library_new: extern "C" fn(*mut ScriptUnwind, *mut *mut ScriptScanner) -> u8,
        /// `std::make_unique<GameScannerInfo>()` stored in the slot, then its `Initialize`.
        pub game_scanner_info_new: extern "C" fn(*mut ScriptUnwind, *mut *mut ScriptScanner) -> u8,
        /// `std::make_unique<GameScannerLibrary>()` stored in the slot, then its `Initialize`.
        pub game_scanner_library_new: extern "C" fn(*mut ScriptUnwind, *mut *mut ScriptScanner) -> u8,
        /// `delete info`: destroy a script's shell, which frees its record.
        pub info_delete: extern "C" fn(*mut ScriptInfo),
        /// `ScriptScanner::RescanDir` of the scanner.
        pub rescan_dir: extern "C" fn(*mut ScriptUnwind, *mut ScriptScanner) -> u8,
        /// `delete scanner`: destroy a scanner's shell, which frees its registry.
        pub scanner_delete: extern "C" fn(*mut ScriptScanner),
        /// The shared table. Only [`Services::shared`] dereferences it.
        pub shared: *const crate::services::Services,
    }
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

    /// `GetDirectory`: the directory to scan in.
    const fn directory(self) -> Subdirectory {
        match self {
            Self::AI_INFO => Subdirectory::AI_DIR,
            Self::AI_LIBRARY => Subdirectory::AI_LIBRARY_DIR,
            Self::GAME_INFO => Subdirectory::GAME_DIR,
            _ => Subdirectory::GAME_LIBRARY_DIR,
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
    /// that matches the content `ci` (its ID and checksum), or null.
    fn find_same_script(&self, ci: &ContentInfo, md5sum: bool) -> *const Info {
        let dir = self.kind.directory();
        self.info_list
            .iter()
            .find(|item| is_same_script(ci, md5sum, item.info, dir))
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

/// `AI::HasAI`, `AI::HasAILibrary`, `Game::HasGame` and `Game::HasGameLibrary`: check whether we
/// have a script of `kind` with the exact characteristics as `ci`. `md5sum` is whether to check
/// the MD5 checksum. The original reads the scanner without a check, as [`find_info`].
#[expect(unsafe_code, reason = "a borrow of the live registry")]
pub(crate) fn has_script(kind: ScriptInfoKind, ci: &ContentInfo, md5sum: bool) -> bool {
    // SAFETY: The registry is live while its scanner exists, and the search changes none.
    let registry = unsafe { &*registry(kind) };
    !registry.find_same_script(ci, md5sum).is_null()
}

/// `ScriptFileChecksumCreator`: the exclusive or of the checksums of a script's files.
struct ScriptFileChecksumCreator {
    /// The final md5sum.
    md5sum: MD5Hash,
    /// The directory to look in.
    dir: Subdirectory,
}

impl ScriptFileChecksumCreator {
    /// Add the file and calculate the md5 sum.
    fn add(&mut self, filename: &[u8]) -> bool {
        // Open the file ...
        let mut size = 0;
        let Some(mut f) = fio_fopen_file(filename, b"rb", self.dir, Some(&mut size)) else {
            return false;
        };

        // ... calculate md5sum...
        let tmp_md5sum = md5_of_file(&mut f, size);

        // ... and xor it to the overall md5sum.
        for (byte, tmp) in self.md5sum.iter_mut().zip(tmp_md5sum) {
            *byte ^= tmp;
        }

        true
    }
}

impl FileScanner for ScriptFileChecksumCreator {
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        _basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        ControlFlow::Continue(self.add(filename))
    }
}

/// The checksum `IsSameScript` compares: of the script's files in its tar, or of the `.nut` files
/// beside its main script. `tar_file` is the tar file the script was in, if any.
fn script_checksum(dir: Subdirectory, tar_file: &[u8], main_script: &[u8]) -> MD5Hash {
    let mut checksum = ScriptFileChecksumCreator {
        md5sum: [0; MD5_HASH_BYTES],
        dir,
    };
    let files = if tar_file.is_empty() {
        None
    } else {
        tar_files(dir, tar_file)
    };
    if let Some(files) = files {
        // The main script is in a tar file, so find all files that
        // are in the same tar and add them to the MD5 checksumming.
        for name in &files {
            // Check the extension.
            let ext = name.iter().rposition(|&c| c == b'.');
            if ext.is_some_and(|ext| native_str_equals_ignore_case(&name[ext..], b".nut")) {
                checksum.add(name);
            }
        }
    } else {
        // There'll always be at least 1 path separator character in a script
        // main script name as the search algorithm requires the main script to
        // be in a subdirectory of the script directory; so <dir>/<path>/main.nut.
        let separator = main_script.iter().rposition(|&c| c == PATHSEPCHAR);
        let path = &main_script[..separator.unwrap_or(main_script.len())];
        Scan {
            scanner: &mut checksum,
            extension: b".nut",
        }
        .scan_directory(path, true)
        .unwrap_or_else(|end| end.terminate());
    }
    checksum.md5sum
}

/// `IsSameScript`: whether `info` is the script `ci` describes, by its short name's ID and,
/// when `md5sum` is set, its files' checksum.
#[allow(unsafe_code, reason = "reads the fields of a record the registry owns")]
fn is_same_script(ci: &ContentInfo, md5sum: bool, info: *const Info, dir: Subdirectory) -> bool {
    // SAFETY (every field read below): `info` is a live record the registry owns; each
    // borrow is one field's, and the checksum reads files alone.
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

    let tar_file = unsafe { (*info).tar_file.as_slice() };
    let main_script = unsafe { (*info).main_script.as_slice() };
    ci.md5sum == script_checksum(dir, tar_file, main_script)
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

/// `ScriptScanner::FindMainScript`: the record of the first script matching `ci`, whose main
/// script C++ returns, or null.
///
/// # Safety
/// `registry` is the shell's live registry and `ci` a live content record.
#[allow(unsafe_code, reason = "the exported symbol and the shell's registry")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_scanner_find_main_script(
    registry: *const Registry,
    ci: *const ContentInfo,
    md5sum: bool,
) -> *const Info {
    // SAFETY: The caller's contract; the search reads files and changes neither.
    unsafe { (*registry).find_same_script(&*ci, md5sum) }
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
    use crate::fileio_func::fixture::{TestSearchPaths, tar_entry};
    use crate::openttd::GameMode;
    use crate::script_info::{openttd_rust_script_info_free, openttd_rust_script_info_new};
    use crate::tcp_content_type::ContentType;
    use crate::test_kit::TestDir;
    use std::cell::{Cell, RefCell};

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
        let shared = Box::leak(Box::new(crate::services::Services {
            settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                ai_developer_tools: DEVELOPER_TOOLS.with(Cell::as_ptr).cast_const(),
                ..crate::settings_type::SettingAddresses::NULL
            })),
            ..crate::test_tables::SHARED
        }));
        Services {
            shared,
            info_delete: delete,
            ..Services::TEST_TABLE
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
    /// `md5sum` it matches by ID alone. With it the checksum decides: the exclusive or of those
    /// of the `.nut` files, of the script's tar, or of its folder and the folders below where
    /// there is no tar or none the game knows.
    #[test]
    #[expect(unsafe_code, reason = "the test builds and frees the record it passes")]
    fn same_script_by_id_and_checksum() {
        // The game finds the folder of a script by the separator of the system.
        let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
        let dir = TestDir::new();
        let _paths = TestSearchPaths::new(&[&dir]);
        for (name, contents) in [
            ("ai/loose/main.nut", &b"one"[..]),
            ("ai/loose/sub/more.NUT", b"two"),
            ("ai/loose/empty.nut", b""),
            ("ai/loose/readme.txt", b"three"),
        ] {
            dir.write(name, contents);
        }
        let tar = [
            tar_entry("script/main.nut", b'0', b"one"),
            tar_entry("script/lang/notes.txt", b'0', b"three"),
            tar_entry("script/z.nut", b'0', b"four"),
        ];
        let tar = dir.write(&native("ai/script.tar"), &tar.concat());
        assert!(crate::fileio_func::tar::add_file(
            Subdirectory::AI_DIR,
            &tar
        ));
        // The MD5 digests of the contents, by `md5sum`: f97c5d29941bfb1b2fdab0874906ab82 of
        // "one", b8a9f715dbb64fd5c56e7783c6820a61 of "two", d41d8cd98f00b204e9800998ecf8427e of
        // nothing and 8cbad96aced40b3838dd9f07f6ef5772 of "four".
        let loose: MD5Hash = 0x95c8_26e5_c0ad_06ca_0334_ce9c_637c_e39d_u128.to_be_bytes();
        let in_tar: MD5Hash = 0x75c6_8443_5acf_f023_1707_2f80_bfe9_fcf0_u128.to_be_bytes();

        let info = script(2, ScriptInfoKind::AI_INFO, b"Name", 1);
        let set = |short_name: &[u8], tar_file: &[u8], main_script: &[u8]| {
            // SAFETY: The record is live, and no other reference reaches it.
            unsafe {
                (*info).short_name = NativeVec::from_vec(short_name.to_vec());
                (*info).tar_file = NativeVec::from_vec(tar_file.to_vec());
                (*info).main_script = NativeVec::from_vec(main_script.to_vec());
            }
        };
        let same = |unique_id, md5sum: Option<MD5Hash>| {
            let ci = ContentInfo {
                r#type: ContentType::CONTENT_TYPE_AI.to_underlying(),
                id: 1,
                filesize: 1,
                unique_id,
                md5sum: md5sum.unwrap_or([7; 16]),
                state: 0,
                upgrade: false,
            };
            is_same_script(&ci, md5sum.is_some(), info, Subdirectory::AI_DIR)
        };
        let main_script = dir.name(&native("ai/loose/main.nut"));
        set(b"ABCD", b"", &main_script);
        assert!(same(0x4443_4241, None));
        assert!(!same(0x4443_4242, None));
        assert!(same(0x4443_4241, Some(loose)));
        assert!(!same(0x4443_4242, Some(loose)));
        assert!(!same(0x4443_4241, Some(in_tar)));
        // A tar the game does not know leaves the folder of the main script.
        set(b"ABCD", b"unknown.tar", &main_script);
        assert!(same(0x4443_4241, Some(loose)));
        let member = native("script.tar/script/main.nut");
        set(b"ABCD", &tar, member.as_bytes());
        assert!(same(0x4443_4241, Some(in_tar)));
        // A short name of more than four bytes uses its first four.
        set(b"ABCDE", b"", &main_script);
        assert!(same(0x4443_4241, None));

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
        let s = services();
        let saved_mode = crate::session::game_mode();
        let state = crate::script_object::get_randomizer(Owner::OWNER_NONE);
        // SAFETY: The process-wide state, which the process's one test reaches.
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
}
