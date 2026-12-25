/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The game script's strings (`game/game_text.cpp`, `game/game_text.hpp`): the raw lines of its
//! language files, which a save holds, and what the compiler of `openttd-strgen` makes of them.
//!
//! [`CURRENT`] holds `_current_gamestrings_data`. Only a game script that registers its translation
//! and the load of the `GSTR` chunk (`saveload/game_sl.rs`) replace it: a new game without a script
//! and a save without the chunk leave the old strings, and the next save writes them.
//!
//! Every entry runs with the game-state mutex held. A replacement never runs during a script API
//! call or while a string is formatted, so the views that [`with_current`] and the exports give
//! hold for the call that reads them. Strings are compiled outside the static: the compiler logs,
//! and what a log line reaches may read the static.

use crate::control_codes::{SCC_RAW_STRING_POINTER, SCC_STRING};
use crate::debug::{Bytes, debug};
use crate::fileio_func::scan::{FileScanner, Scan};
use crate::fileio_func::{PATHSEPCHAR, fio_check_file_exists, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio;
use crate::strings_type::StringIndexInTab;
use crate::tar_type::{with_tar_filelist, with_tar_list};
use openttd_core::byte_strings::{WHITESPACE_OR_NEWLINE, trim_view};
use openttd_core::language::LanguagePackHeader;
use openttd_strgen::strgen_base::{
    Fatal, HeaderWriter, LanguageWriter, Location, Reports, Source, StrgenState, StringData,
    StringReader, extract_command_string, handle_pragma, translate_cmd_for_compare,
};
use openttd_strgen::strgen_tables::Cmd;
use std::ops::ControlFlow;

/// `StringParam::ParamType`: the kind of a game string's parameter.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParamType(u8);
impl ParamType {
    /// A parameter no command of the string consumes.
    pub(crate) const UNUSED: Self = Self(0);
    /// `{RAW_STRING}`.
    pub(crate) const RAW_STRING: Self = Self(1);
    /// `{STRING}` and the commands that compare as it.
    pub(crate) const STRING: Self = Self(2);
    /// Every other consuming command.
    pub(crate) const OTHER: Self = Self(3);
}

/// `StringParam`: a parameter of a game string.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StringParam {
    /// The kind of the parameter.
    pub(crate) r#type: ParamType,
    /// The number of parameters the command consumes.
    pub(crate) consumes: u8,
    /// The command's name, empty for an unused parameter.
    pub(crate) cmd: &'static [u8],
}

/// `LanguageStrings`: container for the raw (unencoded) or compiled strings of a language.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LanguageStrings {
    /// Name of the language (base filename).
    pub(crate) language: Vec<u8>,
    /// The lines of the file to pass into the parser/encoder.
    pub(crate) lines: Vec<Vec<u8>>,
}

/// `GameStrings`: container for all the game strings.
#[derive(Debug)]
pub(crate) struct GameStrings {
    /// The current (compiled) language, an index in `compiled_strings`.
    cur_language: Option<usize>,
    /// The raw strings per language, first must be English/the master language!.
    raw_strings: Vec<LanguageStrings>,
    /// The compiled strings per language, first must be English/the master language!.
    compiled_strings: Vec<LanguageStrings>,
    /// The names of the compiled strings.
    string_names: Vec<Vec<u8>>,
    /// The parameters for the strings.
    string_params: Vec<Vec<StringParam>>,
}

/// The module's state.
struct State {
    /// `_current_gamestrings_data`: the currently loaded game strings.
    strings: Option<GameStrings>,
    /// The name of the game's current language: the stem of `_current_language->file`, which C++
    /// still owns. `ReadLanguagePack`, the only writer of `_current_language`, stores each one here
    /// (#1396).
    language: Vec<u8>,
}

/// The process's one state.
static CURRENT: GameState<State> = GameState::new(State {
    strings: None,
    language: Vec::new(),
});

/// What [`with_current`] reads when no strings are loaded.
static NO_STRINGS: GameStrings = GameStrings::new();

/// Read the current game strings. With none loaded the original dereferences a null pointer, which
/// a script without `lang/` can cause; here every string is then unknown. `read` neither loads nor
/// registers strings.
#[expect(
    unsafe_code,
    reason = "a shared borrow of the static that ends with `read`"
)]
pub(crate) fn with_current<R>(read: impl FnOnce(&GameStrings) -> R) -> R {
    // SAFETY: The module's contract: accesses are serialized, and nothing `read` calls replaces the
    // strings.
    let current = unsafe { &*CURRENT.get() };
    read(current.strings.as_ref().unwrap_or(&NO_STRINGS))
}

/// Change the static. `edit` calls nothing that reads it.
#[expect(
    unsafe_code,
    reason = "the only borrow of the static while `edit` runs"
)]
fn edit_current<R>(edit: impl FnOnce(&mut State) -> R) -> R {
    // SAFETY: The module's contract: accesses are serialized, and no view of the strings is live
    // when they change.
    edit(unsafe { &mut *CURRENT.get() })
}

/// What the compiler's messages do in the game: they go to the script debug log.
#[derive(Debug)]
struct GameReports;

impl Reports for GameReports {
    fn warning(&mut self, at: Location<'_>, msg: &[u8]) {
        debug!(
            script,
            0,
            "{}:{}: warning: {}",
            Bytes(at.file),
            at.line,
            Bytes(msg)
        );
    }

    fn error(&mut self, at: Location<'_>, msg: &[u8]) {
        debug!(
            script,
            0,
            "{}:{}: error: {}",
            Bytes(at.file),
            at.line,
            Bytes(msg)
        );
    }

    fn fatal(&mut self, at: Location<'_>, msg: &[u8]) {
        debug!(
            script,
            0,
            "{}:{}: FATAL: {}",
            Bytes(at.file),
            at.line,
            Bytes(msg)
        );
    }

    fn log_error(&mut self, _at: Location<'_>, msg: &[u8]) -> Result<(), Fatal> {
        debug!(misc, 0, "{}", Bytes(msg));
        Ok(())
    }
}

/// `ReadRawLanguageStrings`: read all the raw language strings from the given file, `None` upon
/// error.
fn read_raw_language_strings(file: &[u8]) -> Option<LanguageStrings> {
    let mut to_read = 0;
    let fh = fio_fopen_file(file, b"rb", Subdirectory::GAME_DIR, Some(&mut to_read))?;

    let pos = file.iter().rposition(|&c| c == PATHSEPCHAR)?;
    let langname = &file[pos + 1..];

    /* Check for invalid empty filename */
    if langname.is_empty() || langname[0] == b'.' {
        return None;
    }

    let stem = langname.split(|&c| c == b'.').next().unwrap_or(langname);
    let mut ret = LanguageStrings {
        language: stem.to_vec(),
        lines: Vec::new(),
    };

    let mut buffer = [0; 2048];
    while to_read != 0
        && let Some(view) = stdio::read_line(fh.as_ptr(), &mut buffer)
    {
        ret.lines
            .push(trim_view(view, WHITESPACE_OR_NEWLINE).to_vec());
        to_read = to_read.saturating_sub(view.len());
    }

    Some(ret)
}

/// `StringListReader`: a reader that simply reads the lines of a list.
struct StringListReader<'a>(std::slice::Iter<'a, Vec<u8>>);

impl<'a> StringListReader<'a> {
    /// The reader of `strings`. `master` is whether we are reading the master file, `translation`
    /// whether we are reading a translation.
    fn new(
        strings: &'a LanguageStrings,
        master: bool,
        translation: bool,
    ) -> StringReader<'a, Self> {
        StringReader {
            source: Self(strings.lines.iter()),
            file: &strings.language,
            master,
            translation,
        }
    }
}

impl Source for StringListReader<'_> {
    fn read_line(&mut self) -> Option<Vec<u8>> {
        self.0.next().cloned()
    }

    fn handle_pragma(
        &mut self,
        str: &[u8],
        _master: bool,
        _data: &mut StringData,
        strgen: &mut StrgenState<'_>,
    ) -> Result<(), Fatal> {
        handle_pragma(str, strgen)
    }
}

/// `TranslationWriter`: class for writing an encoded language to the list of its strings.
struct TranslationWriter<'a>(&'a mut Vec<Vec<u8>>);

impl LanguageWriter for TranslationWriter<'_> {
    fn write_header(&mut self, _header: &LanguagePackHeader) {
        /* We don't use the header. */
    }

    fn write_length(&mut self, _length: usize, _strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
        /* We don't write the length. */
        Ok(())
    }

    fn write(&mut self, buffer: &[u8]) {
        self.0.push(buffer.to_vec());
    }
}

/// `StringNameWriter`: class for writing the string IDs to the list of string names.
struct StringNameWriter<'a>(&'a mut Vec<Vec<u8>>);

impl HeaderWriter for StringNameWriter<'_> {
    fn write_string_id(&mut self, name: &[u8], stringid: usize) {
        if stringid == self.0.len() {
            self.0.push(name.to_vec());
        }
    }
}

/// `LanguageScanner`: scanner to find language files in a `GameScript` directory.
struct LanguageScanner<'a> {
    /// The raw strings the scanner adds to.
    raw_strings: &'a mut Vec<LanguageStrings>,
    /// The file that is already there.
    exclude: &'a [u8],
}

impl LanguageScanner<'_> {
    /// `AddFile`: whether the file is, or already was, among the strings.
    fn add(&mut self, filename: &[u8]) -> bool {
        if self.exclude == filename {
            return true;
        }

        let Some(ls) = read_raw_language_strings(filename) else {
            return false;
        };
        self.raw_strings.push(ls);
        true
    }
}

impl FileScanner for LanguageScanner<'_> {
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

/// The language files in `ldir` of the tar `tar_filename`, in the order of the list; `None` when
/// the tar is not known.
fn tar_language_files(tar_filename: &[u8], ldir: &[u8]) -> Option<Vec<Vec<u8>>> {
    let game_dir = Subdirectory::GAME_DIR;
    if !with_tar_list(game_dir, |list| list.contains_key(tar_filename)) {
        return None;
    }
    Some(with_tar_filelist(game_dir, |list| {
        list.iter()
            .filter(|(_, entry)| entry.tar_filename == tar_filename)
            /* Check the path and extension. */
            .filter(|(name, _)| name.starts_with(ldir) && name.ends_with(b".txt"))
            .map(|(name, _)| name.clone())
            .collect()
    }))
}

/// The main script of the running game script, and the tar that holds it, empty for none.
#[expect(unsafe_code, reason = "reads the live info of the running game script")]
fn main_script_and_tar() -> (Vec<u8>, Vec<u8>) {
    let info = crate::game::get_info();
    native_assert!(!info.is_null());
    // SAFETY: `Game::StartNew` stores the info of a registered script before it initializes the
    // instance, which registers the translation; nothing changes the record during this call.
    unsafe {
        (
            (*info).main_script.as_slice().to_vec(),
            (*info).tar_file.as_slice().to_vec(),
        )
    }
}

/// `LoadTranslations`: load all translations that we know of. Returns the container with all
/// (compiled) translations.
fn load_translations() -> Option<GameStrings> {
    let (mut basename, tar_filename) = main_script_and_tar();
    let e = basename.iter().rposition(|&c| c == PATHSEPCHAR)?;
    basename.truncate(e + 1);

    let ldir = [&*basename, b"lang", &[PATHSEPCHAR]].concat();
    let filename = [&*ldir, b"english.txt"].concat();
    if !fio_check_file_exists(&filename, Subdirectory::GAME_DIR) {
        return None;
    }

    let mut gs = GameStrings::new();
    gs.raw_strings.push(read_raw_language_strings(&filename)?);

    /* Scan for other language files */
    let mut scanner = LanguageScanner {
        raw_strings: &mut gs.raw_strings,
        exclude: &filename,
    };

    let tar_files = if tar_filename.is_empty() {
        None
    } else {
        tar_language_files(&tar_filename, &ldir)
    };
    if let Some(tar_files) = tar_files {
        /* The main script is in a tar file, so find all files that
         * are in the same tar and add them to the langfile scanner. */
        for name in &tar_files {
            scanner.add(name);
        }
    } else {
        /* Scan filesystem */
        let mut scan = Scan {
            scanner: &mut scanner,
            extension: b".txt",
        };
        /* The original catches the error that ends a scan, and has no translations then. */
        scan.scan_directory(&ldir, false).ok()?;
    }

    gs.compile().ok()?;
    Some(gs)
}

/// `GetParamType`.
fn get_param_type(cs: Cmd) -> ParamType {
    if cs.value == SCC_RAW_STRING_POINTER {
        return ParamType::RAW_STRING;
    }
    if cs.value == SCC_STRING || Some(cs) != translate_cmd_for_compare(Some(cs)) {
        return ParamType::STRING;
    }
    ParamType::OTHER
}

/// `ExtractStringParams`: append the parameters of each string of `data` to `params`.
fn extract_string_params(
    data: &StringData,
    params: &mut Vec<Vec<StringParam>>,
    strgen: &mut StrgenState<'_>,
) -> Result<(), Fatal> {
    for ls in data.strings.iter().flatten() {
        let commands = extract_command_string(&ls.english, strgen)?.consuming_commands;

        /* Skip empty param unless a non empty param exist after it. */
        let used = commands
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1);
        params.push(
            commands[..used]
                .iter()
                .map(|cs| match cs {
                    None => StringParam {
                        r#type: ParamType::UNUSED,
                        consumes: 1,
                        cmd: b"",
                    },
                    &Some(cs) => StringParam {
                        r#type: get_param_type(cs),
                        consumes: cs.consumes,
                        cmd: cs.cmd.as_bytes(),
                    },
                })
                .collect(),
        );
    }
    Ok(())
}

impl GameStrings {
    /// No strings.
    const fn new() -> Self {
        Self {
            cur_language: None,
            raw_strings: Vec::new(),
            compiled_strings: Vec::new(),
            string_names: Vec::new(),
            string_params: Vec::new(),
        }
    }

    /// `Compile`: compile the language. What a failure leaves compiled stays.
    ///
    /// Errors count only until the next file is parsed: one that `StringData::Version` or the
    /// writer finds in a command stops nothing.
    fn compile(&mut self) -> Result<(), Fatal> {
        let mut reports = GameReports;
        let mut strgen = StrgenState::new(&mut reports);
        let mut data = StringData::new(32);
        StringListReader::new(&self.raw_strings[0], true, false)
            .parse_file(&mut data, &mut strgen)?;
        if strgen.errors != 0 {
            return Err(Fatal);
        }

        /* The game has no use for the version, but undefined commands are reported on the way. */
        data.version(&mut strgen)?;

        extract_string_params(&data, &mut self.string_params, &mut strgen)?;

        StringNameWriter(&mut self.string_names).write_header(&data);

        for p in &self.raw_strings {
            data.free_translation();
            StringListReader::new(p, false, p.language != b"english")
                .parse_file(&mut data, &mut strgen)?;
            if strgen.errors != 0 {
                return Err(Fatal);
            }

            let mut strings = LanguageStrings {
                language: p.language.clone(),
                lines: Vec::new(),
            };
            let written = TranslationWriter(&mut strings.lines).write_lang(&data, &mut strgen);
            self.compiled_strings.push(strings);
            written?;
        }
        Ok(())
    }

    /// `ReconsiderGameScriptLanguage`: the strings of the game's language `language`, else the
    /// first. A failed compile can leave none, whose first element the original takes the address
    /// of without reading it.
    fn reconsider_language(&mut self, language: &[u8]) {
        let found = self
            .compiled_strings
            .iter()
            .position(|p| p.language == language);
        self.cur_language = found.or((!self.compiled_strings.is_empty()).then_some(0));
    }

    /// `GetGameStringPtr`: get the encoded string of a particular game string, `None` for
    /// `STR_UNDEFINED`.
    fn string(&self, id: StringIndexInTab) -> Option<&[u8]> {
        let language = &self.compiled_strings[self.cur_language?];
        language.lines.get(id.base() as usize).map(Vec::as_slice)
    }

    /// `GetGameStringParams`: get the string parameters of a particular game string.
    pub(crate) fn params(&self, id: StringIndexInTab) -> &[StringParam] {
        /* An empty result for STR_UNDEFINED. */
        self.string_params
            .get(id.base() as usize)
            .map_or(&[], Vec::as_slice)
    }

    /// `GetGameStringName`: get the name of a particular game string.
    pub(crate) fn name(&self, id: StringIndexInTab) -> &[u8] {
        /* The name for STR_UNDEFINED. */
        self.string_names
            .get(id.base() as usize)
            .map_or(b"STR_UNDEFINED", Vec::as_slice)
    }
}

/// `ReconsiderGameScriptLanguage`: reconsider the game script language, so we use the right one.
fn reconsider_game_script_language() {
    edit_current(|current| {
        if let Some(gs) = &mut current.strings {
            gs.reconsider_language(&current.language);
        }
    });
}

/// The start of the `GSTR` load: the new, empty strings replace the current ones.
pub(crate) fn start_load() {
    edit_current(|current| current.strings = Some(GameStrings::new()));
}

/// Add a loaded language to the strings of [`start_load`].
pub(crate) fn add_loaded(ls: LanguageStrings) {
    edit_current(|current| {
        if let Some(gs) = &mut current.strings {
            gs.raw_strings.push(ls);
        }
    });
}

/// The end of the `GSTR` load: compile the loaded strings and choose their language. After a
/// failure they stay without one.
pub(crate) fn finish_load() -> Result<(), Fatal> {
    /* If there were no strings in the savegame, there are no strings */
    let loaded = edit_current(|current| {
        current
            .strings
            .take()
            .filter(|gs| !gs.raw_strings.is_empty())
    });
    let Some(mut gs) = loaded else {
        return Ok(());
    };

    let compiled = gs.compile();
    edit_current(|current| current.strings = Some(gs));
    compiled?;
    reconsider_game_script_language();
    Ok(())
}

/// The raw strings of each language, for the save: their first record and their count.
pub(crate) fn raw_strings() -> (*mut LanguageStrings, usize) {
    edit_current(|current| {
        current
            .strings
            .as_mut()
            .map_or((std::ptr::null_mut(), 0), |gs| {
                (gs.raw_strings.as_mut_ptr(), gs.raw_strings.len())
            })
    })
}

/// The part of `RegisterGameTranslation` before the VM: load the running game script's
/// translations in place of the current strings. Returns the number of string names, which is zero
/// only when there are no translations: the names writer names at least `STR_LAST_STRINGID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_text_load_translations() -> usize {
    let loaded = load_translations();
    let names = loaded.as_ref().map_or(0, |gs| gs.string_names.len());
    edit_current(|current| current.strings = loaded);
    names
}

/// The name of the game string `id`. The view holds until the strings are replaced.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_text_name(id: u32) -> ByteSpan {
    with_current(|gs| ByteSpan::of(gs.name(StringIndexInTab::from_base(id))))
}

/// `GetGameStringPtr` without its fallback: the encoded string of the game string `id`, or a null
/// pointer when there is none. The view holds until the strings are replaced.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_text_string(id: u32) -> ByteSpan {
    with_current(|gs| {
        gs.string(StringIndexInTab::from_base(id))
            .map_or(ByteSpan::EMPTY, ByteSpan::of)
    })
}

/// `ReconsiderGameScriptLanguage` once a game script has registered its translation.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_text_reconsider_language() {
    reconsider_game_script_language();
}

/// `ReconsiderGameScriptLanguage` once `ReadLanguagePack` has made the language file with the stem
/// `language` the current one.
///
/// # Safety
/// `language` views live bytes.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_game_text_set_language(language: ByteSpan) {
    // SAFETY: This function's contract.
    let language = unsafe { language.bytes() }.to_vec();
    edit_current(|current| current.language = language);
    reconsider_game_script_language();
}

/// Test-only: game strings set for one test.
#[cfg(test)]
pub(crate) mod test_support {
    use super::{GameStrings, LanguageStrings, ParamType, StringParam, edit_current};

    /// One game string of the fixture: its name and its parameters.
    pub(crate) struct GameString {
        pub(crate) name: &'static [u8],
        pub(crate) params: Vec<StringParam>,
    }

    /// A parameter of `kind` consuming `consumes`, written by `cmd`.
    pub(crate) fn param(kind: ParamType, consumes: u8, cmd: &'static [u8]) -> StringParam {
        StringParam {
            r#type: kind,
            consumes,
            cmd,
        }
    }

    /// The raw strings of the current game strings, which are gone then.
    pub(crate) fn take_raw_strings() -> Vec<LanguageStrings> {
        edit_current(|current| current.strings.take()).map_or_else(Vec::new, |gs| gs.raw_strings)
    }

    /// Make `strings` the current game strings, by index.
    pub(crate) fn set(strings: Vec<GameString>) {
        let (string_names, string_params) = strings
            .into_iter()
            .map(|string| (string.name.to_vec(), string.params))
            .unzip();
        edit_current(|current| {
            current.strings = Some(GameStrings {
                string_names,
                string_params,
                ..GameStrings::new()
            });
        });
    }
}

#[cfg(test)]
mod tests;
