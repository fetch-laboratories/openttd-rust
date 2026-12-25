/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The compiler of language files (`strgen/strgen_base.cpp`, `strgen/strgen.h`).
//!
//! The strgen tool, the build script of `openttd-kernels` and the game, for the strings of a game
//! script (`game_text.rs`), run this one compiler. They differ in where lines come from
//! ([`Source`]), where output goes ([`HeaderWriter`], [`LanguageWriter`]) and what a message does
//! ([`Reports`]).
//!
//! Text is bytes: names, values and messages may hold invalid UTF-8, which the original prints as
//! it came.

use crate::strgen_tables::{Cmd, CmdFlag, PLURAL_FORMS, ParseCmdProc};
use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, WHITESPACE_OR_NEWLINE, trim_view};
use openttd_core::control_codes::{
    SCC_ARG_INDEX, SCC_GENDER_INDEX, SCC_GENDER_LIST, SCC_PLURAL_LIST, SCC_SET_CASE,
    SCC_SWITCH_CASE,
};
use openttd_core::language::{LanguagePackHeader, MAX_NUM_CASES, MAX_NUM_GENDERS};
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};
use openttd_core::strings_type::TAB_SIZE;
use openttd_core::utf8;
use std::collections::HashMap;
use std::ffi::c_char;
use std::fmt;

/// `fmt::format` over byte strings: the parts, one after the other.
macro_rules! message {
    ($($part:expr),+ $(,)?) => {
        [$(AsRef::<[u8]>::as_ref(&$part)),+].concat()
    };
}
pub(crate) use message;

/// A fatal error, which has been reported: the exception `StrgenFatalI` throws.
#[derive(Debug, PartialEq, Eq)]
pub struct Fatal;

/// The place in the input a message refers to.
#[derive(Clone, Copy, Debug)]
pub struct Location<'a> {
    /// `_strgen.file`.
    pub file: &'a [u8],
    /// `_strgen.cur_line`.
    pub line: usize,
    /// `_strgen.translation`.
    pub translation: bool,
}

/// What a message does: `StrgenWarningI`, `StrgenErrorI` and `StrgenFatalI`, which the tool and
/// the game each define, without the counting that both do.
pub trait Reports: fmt::Debug {
    /// `StrgenWarningI`.
    fn warning(&mut self, at: Location<'_>, msg: &[u8]);
    /// `StrgenErrorI`.
    fn error(&mut self, at: Location<'_>, msg: &[u8]);
    /// `StrgenFatalI`, before it throws.
    fn fatal(&mut self, at: Location<'_>, msg: &[u8]);
    /// `StringConsumer::LogError`: an integer that cannot be read.
    ///
    /// # Errors
    /// [`Fatal`] where the message ends the run; otherwise the integer reads as zero.
    fn log_error(&mut self, at: Location<'_>, msg: &[u8]) -> Result<(), Fatal>;
}

/// `StrgenState`: the state the reader and the writers of one run share.
#[derive(Debug)]
pub struct StrgenState<'a> {
    /// The filename of the input, so we can refer to it in errors/warnings
    pub file: Vec<u8>,
    /// The current line we're parsing in the input file
    pub cur_line: usize,
    /// The errors in the current file.
    pub errors: usize,
    /// The warnings in the current file.
    pub warnings: usize,
    /// Whether to warn about untranslated strings.
    pub show_warnings: bool,
    /// Whether to mark untranslated strings with `<TODO>`.
    pub annotate_todos: bool,
    /// Is the current file actually a translation or not
    pub translation: bool,
    /// Header information about a language.
    pub lang: LanguagePackHeader,
    reports: &'a mut dyn Reports,
}

impl<'a> StrgenState<'a> {
    /// The state before the first file.
    pub fn new(reports: &'a mut dyn Reports) -> Self {
        Self {
            file: b"(unknown file)".to_vec(),
            cur_line: 0,
            errors: 0,
            warnings: 0,
            show_warnings: false,
            annotate_todos: false,
            translation: false,
            lang: LanguagePackHeader::default(),
            reports,
        }
    }

    /// The reports, and the place a message refers to now.
    fn reports(&mut self) -> (&mut dyn Reports, Location<'_>) {
        let at = Location {
            file: &self.file,
            line: self.cur_line,
            translation: self.translation,
        };
        (self.reports, at)
    }

    /// `StrgenWarning`.
    pub fn warning(&mut self, msg: &[u8]) {
        let (reports, at) = self.reports();
        reports.warning(at, msg);
        self.warnings += 1;
    }

    /// `StrgenError`.
    pub fn error(&mut self, msg: &[u8]) {
        let (reports, at) = self.reports();
        reports.error(at, msg);
        self.errors += 1;
    }

    /// `StrgenFatal`: reports the error and returns it, for the caller to throw.
    #[must_use]
    pub fn fatal(&mut self, msg: &[u8]) -> Fatal {
        let (reports, at) = self.reports();
        reports.fatal(at, msg);
        Fatal
    }

    /// `StringConsumer::LogError`.
    pub(crate) fn log_error(&mut self, msg: &[u8]) -> Result<(), Fatal> {
        let (reports, at) = self.reports();
        reports.log_error(at, msg)
    }
}

/// Container for the different cases of a string.
#[derive(Debug)]
struct Case {
    /// The index of the case.
    caseidx: u8,
    /// The translation of the case.
    string: Vec<u8>,
}

/// Information about a single string.
#[derive(Debug)]
pub struct LangString {
    /// Name of the string.
    pub name: Vec<u8>,
    /// English text.
    pub english: Vec<u8>,
    /// Translated text.
    translated: Vec<u8>,
    /// The index in the language file.
    index: usize,
    /// Line of string in source-file.
    line: usize,
    /// Cases of the translation.
    translated_cases: Vec<Case>,
}

impl LangString {
    /// Free all data related to the translation.
    fn free_translation(&mut self) {
        self.translated.clear();
        self.translated_cases.clear();
    }
}

/// Information about the currently known strings.
#[derive(Debug)]
pub struct StringData {
    /// List of all known strings.
    pub strings: Vec<Option<Box<LangString>>>,
    /// Lookup table for the strings: the index in `strings` of each name.
    name_to_string: HashMap<Vec<u8>, usize>,
    /// The number of 'tabs' of strings.
    tabs: usize,
    /// The maximum number of strings.
    pub max_strings: usize,
    /// The next string ID to allocate.
    pub next_string_id: usize,
}

impl StringData {
    /// Create a new string data container for at most `tabs` tabs of strings.
    #[must_use]
    pub fn new(tabs: usize) -> Self {
        let max_strings = tabs * TAB_SIZE as usize;
        let mut strings = Vec::new();
        strings.resize_with(max_strings, || None);
        Self {
            strings,
            name_to_string: HashMap::new(),
            tabs,
            max_strings,
            next_string_id: 0,
        }
    }

    /// Free all data related to the translation.
    pub fn free_translation(&mut self) {
        for ls in self.strings.iter_mut().flatten() {
            ls.free_translation();
        }
    }

    /// Add a newly created `LangString`.
    fn add(&mut self, ls: LangString) {
        self.name_to_string.insert(ls.name.clone(), ls.index);
        let index = ls.index;
        self.strings[index] = Some(Box::new(ls));
    }

    /// Find a `LangString` based on the string name.
    fn find(&mut self, s: &[u8]) -> Option<&mut LangString> {
        let index = *self.name_to_string.get(s)?;
        self.strings[index].as_deref_mut()
    }

    /// Make a hash of the file to get a unique "version number"
    ///
    /// # Errors
    /// A fatal error in a command of a string.
    pub fn version(&self, strgen: &mut StrgenState<'_>) -> Result<u32, Fatal> {
        let mut hash = 0_u32;

        for (i, ls) in self.strings.iter().enumerate() {
            let Some(ls) = ls else {
                continue;
            };
            hash ^= product(i, 0x71_7239);
            hash = version_step(hash, 0xDEAD_BEEF);
            hash = version_hash_str(hash, &ls.name);

            let mut consumer = StringConsumer::new(&ls.english);
            while let Some(cs) = parse_command_string(&mut consumer, strgen)? {
                if cs.cmd.flags.test(CmdFlag::DontCount) {
                    continue;
                }

                hash ^= product(cs.cmd.index(), 0x123_4567);
                hash = version_step(hash, 0x0F00_BAA4);
            }
        }

        Ok(hash)
    }

    /// Count the number of tab elements that are in use.
    fn count_in_use(&self, tab: usize) -> usize {
        self.tab(tab)
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1)
    }

    /// The strings of one tab.
    fn tab(&self, tab: usize) -> &[Option<Box<LangString>>] {
        &self.strings[tab * TAB_SIZE as usize..][..TAB_SIZE as usize]
    }
}

/// The low 32 bits of `index * factor`, which are all the original's 64-bit product adds to a
/// 32-bit hash.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's truncation of the product by ^= on a uint32_t"
)]
const fn product(index: usize, factor: u32) -> u32 {
    (index as u32).wrapping_mul(factor)
}

/// One shift of the version hash, with the feedback `polynomial`.
const fn version_step(hash: u32, polynomial: u32) -> u32 {
    if hash & 1 != 0 {
        hash >> 1 ^ polynomial
    } else {
        hash >> 1
    }
}

/// Create a compound hash of `hash` and the string `s`.
fn version_hash_str(mut hash: u32, s: &[u8]) -> u32 {
    for &c in s {
        /* The original adds a char, which is signed on the supported targets. */
        let c = i32::from(c_char::from_ne_bytes([c]));
        hash = hash.rotate_left(3) ^ c.cast_unsigned();
        hash = version_step(hash, 0xDEAD_BEEF);
    }
    hash
}

/// `StringBuilder::PutUtf8`.
fn put_utf8(builder: &mut Vec<u8>, c: u32) {
    let encoded = utf8::encode(c);
    builder.extend_from_slice(&encoded.bytes[..encoded.length]);
}

/// `StringBuilder::PutUint8(static_cast<uint8_t>(value))`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's static_cast to uint8_t"
)]
fn put_uint8(builder: &mut Vec<u8>, value: usize) {
    builder.push(value as u8);
}

/// `static_cast<uint16_t>(value)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's static_cast to uint16_t"
)]
const fn to_uint16(value: usize) -> u16 {
    value as u16
}

/// `StringBuilder::PutUint16LE(static_cast<uint16_t>(value))`.
fn put_uint16_le(builder: &mut Vec<u8>, value: usize) {
    builder.extend_from_slice(&to_uint16(value).to_le_bytes());
}

/// The argument and the offset within it that a plural or gender command names.
///
/// The plural specifier looks like
/// `{NUM} {PLURAL <ARG#> passenger passengers}` then it picks either passenger/passengers
/// depending on the count in NUM
fn parse_rel_num(
    consumer: &mut StringConsumer<'_>,
    strgen: &mut StrgenState<'_>,
) -> Result<(Option<usize>, Option<usize>), Fatal> {
    consumer.skip_until_char_not_in(WHITESPACE_NO_NEWLINE);
    let v = consumer.try_read_integer_base(10);
    let mut offset = None;
    if v.is_some() && consumer.read_char_if(b':') {
        /* Take the Nth within */
        offset = consumer.try_read_integer_base(10);
        if offset.is_none() {
            return Err(strgen.fatal(b"Expected number for substring parameter"));
        }
    }
    Ok((v, offset))
}

/// Parse out the next word, or `None`
pub(crate) fn parse_word<'a>(
    consumer: &mut StringConsumer<'a>,
    strgen: &mut StrgenState<'_>,
) -> Result<Option<&'a [u8]>, Fatal> {
    consumer.skip_until_char_not_in(WHITESPACE_NO_NEWLINE);
    if !consumer.any_bytes_left() {
        return Ok(None);
    }

    if consumer.read_char_if(b'"') {
        /* parse until next " or NUL */
        let result = consumer.read_until_char(b'"', SeparatorUsage::KEEP_SEPARATOR);
        if !consumer.read_char_if(b'"') {
            return Err(strgen.fatal(b"Unterminated quotes"));
        }
        Ok(Some(result))
    } else {
        /* proceed until whitespace or NUL */
        Ok(Some(consumer.read_until_char_in(WHITESPACE_NO_NEWLINE)))
    }
}

/// The remaining words of a plural or gender command.
fn parse_words<'a>(
    consumer: &mut StringConsumer<'a>,
    strgen: &mut StrgenState<'_>,
) -> Result<Vec<&'a [u8]>, Fatal> {
    let mut words = Vec::new();
    while let Some(word) = parse_word(consumer, strgen)? {
        words.push(word);
    }
    Ok(words)
}

/// This is encoded like
///  `CommandByte` <ARG#> <NUM> {Length of each string} {each string}
fn emit_word_list(
    builder: &mut Vec<u8>,
    words: &[&[u8]],
    strgen: &mut StrgenState<'_>,
) -> Result<(), Fatal> {
    put_uint8(builder, words.len());
    for (i, word) in words.iter().enumerate() {
        if word.len() > usize::from(u8::MAX) {
            return Err(strgen.fatal(&message![
                "WordList ",
                (i + 1).to_string(),
                "/",
                words.len().to_string(),
                " string '",
                word,
                "' too long, max bytes ",
                u8::MAX.to_string(),
            ]));
        }
        put_uint8(builder, word.len());
    }
    for word in words {
        builder.extend_from_slice(word);
    }
    Ok(())
}

/// `ResolveCaseName`: the index of a case, counted from 1.
fn resolve_case_name(str: &[u8], strgen: &mut StrgenState<'_>) -> Result<u8, Fatal> {
    let case_idx = strgen.lang.get_case_index(str);
    if case_idx >= MAX_NUM_CASES {
        return Err(strgen.fatal(&message!["Invalid case-name '", str, "'"]));
    }
    Ok(case_idx + 1)
}

/// `ParsedCommandString`: one command of a string.
struct ParsedCommandString<'a> {
    cmd: Cmd,
    param: &'a [u8],
    argno: Option<usize>,
    casei: Option<u8>,
}

/// `ParseCommandString`: the next command.
///
/// returns `None` on eof, and after an error
fn parse_command_string<'a>(
    consumer: &mut StringConsumer<'a>,
    strgen: &mut StrgenState<'_>,
) -> Result<Option<ParsedCommandString<'a>>, Fatal> {
    /* Scan to the next command, exit if there's no next command. */
    consumer.skip_until_char(b'{', SeparatorUsage::KEEP_SEPARATOR);
    if !consumer.read_char_if(b'{') {
        return Ok(None);
    }

    let argno = consumer.try_read_integer_base::<u32>(10);
    if argno.is_some() && !consumer.read_char_if(b':') {
        return Err(strgen.fatal(b"missing arg #"));
    }

    /* parse command name */
    let command = consumer.read_until_char_in(b"} =.");
    let Some(cmd) = Cmd::find(command) else {
        strgen.error(&message!["Undefined command '", command, "'"]);
        return Ok(None);
    };

    /* parse case */
    let mut casei = None;
    if consumer.read_char_if(b'.') {
        if !cmd.flags.test(CmdFlag::Case) {
            return Err(strgen.fatal(&message!["Command '", cmd.cmd, "' can't have a case"]));
        }

        let case_name = consumer.read_until_char_in(b"} ");
        casei = Some(resolve_case_name(case_name, strgen)?);
    }

    /* parse params */
    let param = consumer.read_until_char(b'}', SeparatorUsage::KEEP_SEPARATOR);

    if !consumer.read_char_if(b'}') {
        strgen.error(&message!["Missing } from command '", cmd.cmd, "'"]);
        return Ok(None);
    }

    Ok(Some(ParsedCommandString {
        cmd,
        param,
        argno: argno.map(|argno| argno as usize),
        casei,
    }))
}

/// `CmdPair`: a command that consumes no parameters, with its own.
#[derive(Debug, PartialEq, Eq)]
struct CmdPair<'a> {
    cmd: Cmd,
    param: &'a [u8],
}

/// `ParsedCommandStruct`: the commands of a string.
#[derive(Debug)]
pub struct ParsedCommandStruct<'a> {
    non_consuming_commands: Vec<CmdPair<'a>>,
    /// ordered by param #
    pub consuming_commands: [Option<Cmd>; 32],
}

/// `ExtractCommandString`: the commands of the string `s`.
///
/// # Errors
/// A fatal error in a command of the string.
pub fn extract_command_string<'a>(
    s: &'a [u8],
    strgen: &mut StrgenState<'_>,
) -> Result<ParsedCommandStruct<'a>, Fatal> {
    let mut p = ParsedCommandStruct {
        non_consuming_commands: Vec::new(),
        consuming_commands: [None; _],
    };
    let mut consumer = StringConsumer::new(s);

    let mut argidx = 0;
    /* read until next command from a. */
    while let Some(cs) = parse_command_string(&mut consumer, strgen)? {
        /* Sanity checking */
        if cs.argno.is_some() && cs.cmd.consumes == 0 {
            return Err(strgen.fatal(b"Non consumer param can't have a paramindex"));
        }

        if cs.cmd.consumes > 0 {
            if let Some(argno) = cs.argno {
                argidx = argno;
            }
            let Some(command) = p.consuming_commands.get_mut(argidx) else {
                return Err(strgen.fatal(&message!["invalid param idx ", argidx.to_string()]));
            };
            if command.is_some_and(|command| command != cs.cmd) {
                return Err(strgen.fatal(&message!["duplicate param idx ", argidx.to_string()]));
            }

            *command = Some(cs.cmd);
            argidx += 1;
        } else if !cs.cmd.flags.test(CmdFlag::DontCount) {
            // Ignore some of them
            p.non_consuming_commands.push(CmdPair {
                cmd: cs.cmd,
                param: cs.param,
            });
        }
    }

    Ok(p)
}

/// `TranslateCmdForCompare`: the command a translation has for the template's command `a`.
#[must_use]
pub fn translate_cmd_for_compare(a: Option<Cmd>) -> Option<Cmd> {
    match a?.cmd {
        "STRING1" | "STRING2" | "STRING3" | "STRING4" | "STRING5" | "STRING6" | "STRING7"
        | "RAW_STRING" => Cmd::find(b"STRING"),
        _ => a,
    }
}

/// The name of a command, or what messages print for none.
fn cmd_name(cmd: Option<Cmd>) -> &'static str {
    cmd.map_or("<empty>", |cmd| cmd.cmd)
}

/// `CheckCommandsMatch`: whether the translation `a` has the commands of the template `b`.
fn check_commands_match(
    a: &[u8],
    b: &[u8],
    name: &[u8],
    strgen: &mut StrgenState<'_>,
) -> Result<bool, Fatal> {
    /* If we're not translating, i.e. we're compiling the base language,
     * it is pointless to do all these checks as it'll always be correct.
     * After all, all checks are based on the base language.
     */
    if !strgen.translation {
        return Ok(true);
    }

    let mut result = true;

    let templ = extract_command_string(b, strgen)?;
    let mut lang = extract_command_string(a, strgen)?;

    /* The original warns here of "a different # of commands", but compares the max_size() of the
     * two vectors, which is always equal. */

    for templ_nc in &templ.non_consuming_commands {
        /* see if we find it in lang, and zero it out */
        let found = lang
            .non_consuming_commands
            .iter()
            .position(|lang_nc| lang_nc == templ_nc);
        if let Some(found) = found {
            /* it was found in both. zero it out from lang so we don't find it again */
            lang.non_consuming_commands.swap_remove(found);
        } else {
            strgen.warning(&message![
                name,
                ": command '",
                templ_nc.cmd.cmd,
                "' exists in template file but not in language file",
            ]);
            result = false;
        }
    }

    /* if we reach here, all non consumer commands match up.
     * Check if the non consumer commands match up also. */
    for (i, (&templ_c, &lang_c)) in templ
        .consuming_commands
        .iter()
        .zip(&lang.consuming_commands)
        .enumerate()
    {
        if translate_cmd_for_compare(templ_c) != lang_c {
            strgen.warning(&message![
                name,
                ": Param idx #",
                i.to_string(),
                " '",
                cmd_name(translate_cmd_for_compare(lang_c)),
                "' doesn't match with template command '",
                cmd_name(templ_c),
                "'",
            ]);
            result = false;
        }
    }

    Ok(result)
}

/// The parts of a reader that its owner defines: the virtual functions of `StringReader`.
pub trait Source {
    /// Read a single line from the source of strings, or `None` if at the end of the file.
    fn read_line(&mut self) -> Option<Vec<u8>>;

    /// Handle the pragma `str` of the file, of which `master` says if it is the master file.
    ///
    /// # Errors
    /// An unknown pragma or an invalid value.
    fn handle_pragma(
        &mut self,
        str: &[u8],
        master: bool,
        data: &mut StringData,
        strgen: &mut StrgenState<'_>,
    ) -> Result<(), Fatal>;
}

/// `StringReader::HandlePragma`: the pragma that game scripts have too.
///
/// # Errors
/// An unknown pragma or an invalid plural form.
pub fn handle_pragma(str: &[u8], strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
    let mut consumer = StringConsumer::new(str);
    let name = consumer.read_until_char(b' ', SeparatorUsage::SKIP_ALL_SEPARATORS);
    if name == b"plural" {
        let plural_form: u32 = consumer.read_integer_base(10, |msg| strgen.log_error(&msg))?;
        /* The original stores the value in a byte before it checks it. */
        let [plural_form, ..] = plural_form.to_le_bytes();
        strgen.lang.plural_form = plural_form;
        if usize::from(plural_form) >= PLURAL_FORMS.len() {
            return Err(strgen.fatal(&message!["Invalid pluralform ", plural_form.to_string()]));
        }
        Ok(())
    } else {
        Err(strgen.fatal(&message!["unknown pragma '", name, "'"]))
    }
}

/// `StringReader`: helper for reading strings.
#[derive(Debug)]
pub struct StringReader<'a, S> {
    /// Where the lines come from.
    pub source: S,
    /// The file we are reading.
    pub file: &'a [u8],
    /// Are we reading the master file?
    pub master: bool,
    /// Are we reading a translation, implies !master. However, the base translation will have
    /// this false.
    pub translation: bool,
}

impl<S: Source> StringReader<'_, S> {
    /// `HandleString`: read one line, whose strings go to `data`.
    fn handle_string(
        &mut self,
        src: &[u8],
        data: &mut StringData,
        strgen: &mut StrgenState<'_>,
    ) -> Result<(), Fatal> {
        /* Ignore blank lines */
        if src.is_empty() {
            return Ok(());
        }

        let mut consumer = StringConsumer::new(src);
        if consumer.read_char_if(b'#') {
            if consumer.read_char_if(b'#') && !consumer.read_char_if(b'#') {
                self.source
                    .handle_pragma(consumer.read_all(), self.master, data, strgen)?;
            }
            return Ok(()); // ignore comments
        }

        /* Read string name */
        let mut str_name = trim_view(
            consumer.read_until_char(b':', SeparatorUsage::KEEP_SEPARATOR),
            WHITESPACE_NO_NEWLINE,
        );
        if !consumer.read_char_if(b':') {
            strgen.error(b"Line has no ':' delimiter");
            return Ok(());
        }

        /* Read string case */
        let mut casep = None;
        if let Some(index) = str_name.iter().position(|&c| c == b'.') {
            casep = Some(&str_name[index + 1..]);
            str_name = &str_name[..index];
        }

        /* Read string data */
        let value = consumer.read_all();
        validate(value, strgen)?;

        if self.master {
            add_string(str_name, casep.is_some(), value, data, strgen);
            return Ok(());
        }
        translate_string(str_name, casep, value, data, strgen)
    }

    /// `ParseFile`: read the strings of the file into `data`.
    ///
    /// # Errors
    /// The first fatal error in the file.
    pub fn parse_file(
        &mut self,
        data: &mut StringData,
        strgen: &mut StrgenState<'_>,
    ) -> Result<(), Fatal> {
        strgen.warnings = 0;
        strgen.errors = 0;

        strgen.translation = self.translation;
        strgen.file = self.file.to_vec();

        /* For each new file we parse, reset the genders, and language codes. */
        strgen.lang = LanguagePackHeader::default();

        strgen.cur_line = 1;
        while data.next_string_id < data.max_strings {
            let Some(line) = self.source.read_line() else {
                return Ok(());
            };

            self.handle_string(trim_view(&line, WHITESPACE_OR_NEWLINE), data, strgen)?;
            strgen.cur_line += 1;
        }

        if data.next_string_id == data.max_strings {
            strgen.error(&message![
                "Too many strings, maximum allowed is ",
                data.max_strings.to_string(),
            ]);
        }
        Ok(())
    }
}

/// Check string is valid UTF-8
fn validate(value: &[u8], strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
    let mut validation_consumer = StringConsumer::new(value);
    while validation_consumer.any_bytes_left() {
        let Some(c) = validation_consumer.try_read_utf8() else {
            return Err(strgen.fatal(&message!["Invalid UTF-8 sequence in '", value, "'"]));
        };
        if c <= 0x001F // ASCII control character range
            || c == 0x200B // Zero width space
            || (0xE000..=0xF8FF).contains(&c) // Private range
            || (0xFFF0..=0xFFFF).contains(&c)
        // Specials range
        {
            return Err(strgen.fatal(&message![
                "Unwanted UTF-8 character U+",
                format!("{c:04X}"),
                " in sequence '",
                value,
                "'",
            ]));
        }
    }
    Ok(())
}

/// The master file's part of `HandleString`: allocate the string `str_name`.
fn add_string(
    str_name: &[u8],
    has_case: bool,
    value: &[u8],
    data: &mut StringData,
    strgen: &mut StrgenState<'_>,
) {
    if has_case {
        strgen.error(b"Cases in the base translation are not supported.");
        return;
    }

    /* Check if this string already exists.. */
    if data.find(str_name).is_some() {
        strgen.error(&message![
            "String name '",
            str_name,
            "' is used multiple times",
        ]);
        return;
    }

    if let Some(used) = &data.strings[data.next_string_id] {
        strgen.error(&message![
            "String ID 0x",
            format!("{:X}", data.next_string_id),
            " for '",
            str_name,
            "' already in use by '",
            used.name,
            "'",
        ]);
        return;
    }

    /* Allocate a new LangString */
    data.add(LangString {
        name: str_name.to_vec(),
        english: value.to_vec(),
        translated: Vec::new(),
        index: data.next_string_id,
        line: strgen.cur_line,
        translated_cases: Vec::new(),
    });
    data.next_string_id += 1;
}

/// The other files' part of `HandleString`: translate the string `str_name`.
fn translate_string(
    str_name: &[u8],
    casep: Option<&[u8]>,
    value: &[u8],
    data: &mut StringData,
    strgen: &mut StrgenState<'_>,
) -> Result<(), Fatal> {
    /* Check if this string already exists.. */
    let Some(ent) = data.find(str_name) else {
        strgen.warning(&message![
            "String name '",
            str_name,
            "' does not exist in master file",
        ]);
        return Ok(());
    };

    if !ent.translated.is_empty() && casep.is_none() {
        strgen.error(&message![
            "String name '",
            str_name,
            "' is used multiple times",
        ]);
        return Ok(());
    }

    /* make sure that the commands match */
    if !check_commands_match(value, &ent.english, str_name, strgen)? {
        return Ok(());
    }

    if let Some(casep) = casep {
        ent.translated_cases.push(Case {
            caseidx: resolve_case_name(casep, strgen)?,
            string: value.to_vec(),
        });
    } else {
        ent.translated = value.to_vec();
        /* If the string was translated, use the line from the
         * translated language so errors in the translated file
         * are properly referenced to. */
        ent.line = strgen.cur_line;
    }
    Ok(())
}

/// Base class for writing the header, i.e. the `STR_XXX` to numeric value.
pub trait HeaderWriter {
    /// Write the string ID `stringid` of the string `name`.
    fn write_string_id(&mut self, name: &[u8], stringid: usize);

    /// Write the header information.
    fn write_header(&mut self, data: &StringData) {
        let mut last = 0;
        for (i, ls) in data.strings.iter().enumerate() {
            if let Some(ls) = ls {
                self.write_string_id(&ls.name, i);
                last = i;
            }
        }

        self.write_string_id(b"STR_LAST_STRINGID", last);
    }
}

/// The commands of the string being written: `_cur_pcs`, `_cur_ident`, `_cur_argidx` and
/// `_translated`.
struct CommandWriter<'a, 'b, 's> {
    strgen: &'b mut StrgenState<'s>,
    /// `_cur_pcs`: the commands of the English string.
    pcs: ParsedCommandStruct<'a>,
    /// `_cur_ident`: the name of the string.
    ident: &'a [u8],
    /// `_cur_argidx`: the next parameter.
    argidx: usize,
    /// `_translated`: whether the string has a translation.
    translated: bool,
}

impl CommandWriter<'_, '_, '_> {
    fn emit_single_char(&mut self, builder: &mut Vec<u8>, param: &[u8], value: u32) {
        if !param.is_empty() {
            self.strgen.warning(b"Ignoring trailing letters in command");
        }
        put_utf8(builder, value);
    }

    /// The English string's command for the parameter `argidx` of a plural or gender command.
    ///
    /// The original reads past its array for an index of 32 or more, which a game script can
    /// cause. That is undefined; here it is the error `TranslateArgumentIdx` has for the index.
    fn consuming_command(&mut self, argidx: usize) -> Result<Option<Cmd>, Fatal> {
        match self.pcs.consuming_commands.get(argidx) {
            Some(&cmd) => Ok(cmd),
            None => Err(self
                .strgen
                .fatal(&message!["invalid argidx ", argidx.to_string()])),
        }
    }

    fn emit_plural(&mut self, builder: &mut Vec<u8>, param: &[u8]) -> Result<(), Fatal> {
        let mut consumer = StringConsumer::new(param);

        /* Parse out the number, if one exists. Otherwise default to prev arg. */
        let (argidx, offset) = parse_rel_num(&mut consumer, self.strgen)?;
        let Some(argidx) = argidx.or(self.argidx.checked_sub(1)) else {
            return Err(self
                .strgen
                .fatal(b"Plural choice needs positional reference"));
        };

        let cmd = self.consuming_command(argidx)?;
        /* Use default offset */
        let Some(offset) = offset.or(cmd.and_then(|cmd| cmd.default_plural_offset)) else {
            return Err(self.strgen.fatal(&message![
                "Command '",
                cmd_name(cmd),
                "' has no (default) plural position",
            ]));
        };

        /* Parse each string */
        let mut words = parse_words(&mut consumer, self.strgen)?;

        let Some(&last) = words.last() else {
            return Err(self
                .strgen
                .fatal(&message![self.ident, ": No plural words"]));
        };

        let plural_form = usize::from(self.strgen.lang.plural_form);
        let expected = PLURAL_FORMS[plural_form].plural_count;
        if expected != words.len() {
            if self.translated {
                return Err(self.strgen.fatal(&message![
                    self.ident,
                    ": Invalid number of plural forms. Expecting ",
                    expected.to_string(),
                    ", found ",
                    words.len().to_string(),
                    ".",
                ]));
            }
            if self.strgen.show_warnings {
                self.strgen.warning(&message![
                    "'",
                    self.ident,
                    "' is untranslated. Tweaking english string to allow compilation for plural forms",
                ]);
            }
            words.resize(expected, last);
        }

        put_utf8(builder, SCC_PLURAL_LIST);
        put_uint8(builder, plural_form);
        put_uint8(builder, self.translate_argument_idx(argidx, offset)?);
        emit_word_list(builder, &words, self.strgen)
    }

    fn emit_gender(&mut self, builder: &mut Vec<u8>, param: &[u8]) -> Result<(), Fatal> {
        let mut consumer = StringConsumer::new(param);
        if consumer.read_char_if(b'=') {
            /* This is a {G=DER} command */
            let gender = consumer.read_all();
            let nw = self.strgen.lang.get_gender_index(gender);
            if nw >= MAX_NUM_GENDERS {
                return Err(self
                    .strgen
                    .fatal(&message!["G argument '", gender, "' invalid"]));
            }

            /* now nw contains the gender index */
            put_utf8(builder, SCC_GENDER_INDEX);
            builder.push(nw);
            return Ok(());
        }

        /* This is a {G 0 foo bar two} command.
         * If no relative number exists, default to +0 */
        let (argidx, offset) = parse_rel_num(&mut consumer, self.strgen)?;
        let argidx = argidx.unwrap_or(self.argidx);
        let offset = offset.unwrap_or(0);

        let cmd = self.consuming_command(argidx)?;
        if !cmd.is_some_and(|cmd| cmd.flags.test(CmdFlag::Gender)) {
            return Err(self.strgen.fatal(&message![
                "Command '",
                cmd_name(cmd),
                "' can't have a gender",
            ]));
        }

        let words = parse_words(&mut consumer, self.strgen)?;
        if words.len() != usize::from(self.strgen.lang.num_genders) {
            return Err(self.strgen.fatal(b"Bad # of arguments for gender command"));
        }

        /* The original asserts that the command's value is a control code; strgen_tables checks
         * that of every command that can have a gender when it compiles. */
        put_utf8(builder, SCC_GENDER_LIST);
        put_uint8(builder, self.translate_argument_idx(argidx, offset)?);
        emit_word_list(builder, &words, self.strgen)
    }

    /// `TranslateArgumentIdx`: the index of the value `offset` of the parameter `argidx`.
    fn translate_argument_idx(&mut self, argidx: usize, offset: usize) -> Result<usize, Fatal> {
        let cs = self.consuming_command(argidx)?;
        if cs.is_some_and(|cs| usize::from(cs.consumes) <= offset) {
            return Err(self.strgen.fatal(&message![
                "invalid argidx offset ",
                argidx.to_string(),
                ":",
                offset.to_string(),
            ]));
        }

        if cs.is_none() {
            return Err(self
                .strgen
                .fatal(&message!["no command for this argidx ", argidx.to_string(),]));
        }

        let mut sum = 0;
        for (i, cs) in self.pcs.consuming_commands[..argidx].iter().enumerate() {
            if cs.is_none() && sum > i {
                continue;
            }

            sum += cs.map_or(1, |cs| usize::from(cs.consumes));
        }

        Ok(sum + offset)
    }

    fn put_argidx_command(&mut self, builder: &mut Vec<u8>) -> Result<(), Fatal> {
        put_utf8(builder, SCC_ARG_INDEX);
        put_uint8(builder, self.translate_argument_idx(self.argidx, 0)?);
        Ok(())
    }

    /// `PutCommandString`: the string `str` with its commands encoded.
    fn put_command_string(&mut self, str: &[u8]) -> Result<Vec<u8>, Fatal> {
        let mut builder = Vec::new();
        let mut consumer = StringConsumer::new(str);
        self.argidx = 0;

        loop {
            /* Process characters as they are until we encounter a { */
            builder
                .extend_from_slice(consumer.read_until_char(b'{', SeparatorUsage::KEEP_SEPARATOR));
            if !consumer.any_bytes_left() {
                break;
            }

            let Some(cs) = parse_command_string(&mut consumer, self.strgen)? else {
                break;
            };
            let mut cmd = cs.cmd;

            if let Some(casei) = cs.casei {
                put_utf8(&mut builder, SCC_SET_CASE); // {SET_CASE}
                builder.push(casei);
            }

            /* For params that consume values, we need to handle the argindex properly */
            if cmd.consumes > 0 {
                /* Check if we need to output a move-param command */
                if let Some(argno) = cs.argno
                    && argno != self.argidx
                {
                    self.argidx = argno;
                    self.put_argidx_command(&mut builder)?;
                }

                /* Output the one from the master string... it's always accurate. */
                let master = self.pcs.consuming_commands.get(self.argidx);
                let Some(&Some(master)) = master else {
                    return Err(self.strgen.fatal(&message![
                        self.ident,
                        ": No argument exists at position ",
                        self.argidx.to_string(),
                    ]));
                };
                cmd = master;
                self.argidx += 1;
            }

            match cmd.proc {
                ParseCmdProc::EmitSingleChar => {
                    self.emit_single_char(&mut builder, cs.param, cmd.value);
                }
                ParseCmdProc::EmitPlural => self.emit_plural(&mut builder, cs.param)?,
                ParseCmdProc::EmitGender => self.emit_gender(&mut builder, cs.param)?,
            }
        }
        Ok(builder)
    }
}

/// Base class for all language writers.
pub trait LanguageWriter {
    /// Write the header metadata.
    fn write_header(&mut self, header: &LanguagePackHeader);

    /// Write a number of bytes.
    fn write(&mut self, buffer: &[u8]);

    /// Write the length as a simple gamma.
    ///
    /// # Errors
    /// The length is too large.
    fn write_length(&mut self, length: usize, strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
        if length >= 0x4000 {
            return Err(strgen.fatal(b"string too long"));
        }

        let mut buffer = Vec::with_capacity(2);
        if length >= 0xC0 {
            put_uint8(&mut buffer, (length >> 8) | 0xC0);
        }
        put_uint8(&mut buffer, length & 0xFF);
        self.write(&buffer);
        Ok(())
    }

    /// Actually write the language.
    ///
    /// # Errors
    /// The first fatal error in a string.
    fn write_lang(&mut self, data: &StringData, strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
        let mut in_use = Vec::with_capacity(data.tabs);
        for tab in 0..data.tabs {
            let n = data.count_in_use(tab);

            in_use.push(n);
            strgen.lang.offsets[tab] = to_uint16(n);

            for ls in data.tab(tab)[..n].iter().flatten() {
                if ls.translated.is_empty() {
                    strgen.lang.missing = strgen.lang.missing.wrapping_add(1);
                }
            }
        }

        strgen.lang.ident = LanguagePackHeader::IDENT;
        strgen.lang.version = data.version(strgen)?;

        self.write_header(&strgen.lang);

        for (tab, n) in in_use.into_iter().enumerate() {
            for ls in &data.tab(tab)[..n] {
                /* For undefined strings, just set that it's an empty string */
                let Some(ls) = ls else {
                    self.write_length(0, strgen)?;
                    continue;
                };

                let output = compile_string(ls, strgen)?;
                self.write_length(output.len(), strgen)?;
                self.write(&output);
            }
        }
        Ok(())
    }
}

/// `WriteLang`'s output for one string.
fn compile_string(ls: &LangString, strgen: &mut StrgenState<'_>) -> Result<Vec<u8>, Fatal> {
    let mut builder = Vec::new();
    strgen.cur_line = ls.line;

    /* Produce a message if a string doesn't have a translation. */
    if ls.translated.is_empty() {
        if strgen.show_warnings {
            strgen.warning(&message!["'", ls.name, "' is untranslated"]);
        }
        if strgen.annotate_todos {
            builder.extend_from_slice(b"<TODO> ");
        }
    }

    /* Extract the strings and stuff from the english command string */
    let pcs = extract_command_string(&ls.english, strgen)?;
    let translated = !ls.translated_cases.is_empty() || !ls.translated.is_empty();
    let mut writer = CommandWriter {
        strgen,
        pcs,
        ident: &ls.name,
        argidx: 0,
        translated,
    };
    let cmdp = if translated {
        &ls.translated
    } else {
        &ls.english
    };

    if !ls.translated_cases.is_empty() {
        /* Need to output a case-switch.
         * It has this format
         * <0x9E> <NUM CASES> <CASE1> <LEN1> <STRING1> <CASE2> <LEN2> <STRING2> <CASE3> <LEN3> <STRING3> <LENDEFAULT> <STRINGDEFAULT>
         * Each LEN is printed using 2 bytes in little endian order. */
        put_utf8(&mut builder, SCC_SWITCH_CASE);
        put_uint8(&mut builder, ls.translated_cases.len());

        /* Write each case */
        for c in &ls.translated_cases {
            let case_str = writer.put_command_string(&c.string)?;
            builder.push(c.caseidx);
            put_uint16_le(&mut builder, case_str.len());
            builder.extend_from_slice(&case_str);
        }
    }

    let def_str = if cmdp.is_empty() {
        Vec::new()
    } else {
        writer.put_command_string(cmdp)?
    };
    if !ls.translated_cases.is_empty() {
        put_uint16_le(&mut builder, def_str.len());
    }
    builder.extend_from_slice(&def_str);
    Ok(builder)
}
