/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The reader of language files (`strgen/strgen.cpp`), which the strgen tool and the build script
//! of `openttd-kernels` share. The tool's own part is the binary's.

use crate::strgen_base::{
    Fatal, HeaderWriter, LanguageWriter, Location, Reports, Source, StrgenState, StringData,
    StringReader, handle_pragma, message, parse_word,
};
use crate::table_strings::MasterStrings;
use openttd_core::language::{CASE_GENDER_LEN, LanguagePackHeader};
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};
use openttd_core::string_type::NBSP;
use openttd_core::strings_type::{TEXT_TAB_END, TextDirection};
use std::fmt;

/// `FileStringReader`: the lines and pragmas of a language file.
#[derive(Debug)]
pub struct FileSource {
    contents: Vec<u8>,
    position: usize,
}

impl FileSource {
    /// A reader of a file's `contents`.
    #[must_use]
    pub const fn new(contents: Vec<u8>) -> Self {
        Self {
            contents,
            position: 0,
        }
    }
}

/// `strecpy`: copy `src` with its terminator over the start of the field `dst`.
///
/// Text of the field's size less one is too long already.
fn strecpy<const N: usize>(
    src: &[u8],
    strgen: &mut StrgenState<'_>,
    dst: fn(&mut LanguagePackHeader) -> &mut [u8; N],
) -> Result<(), Fatal> {
    /* Ensure source string fits with NUL terminator; dst must be at least 1 character longer than src. */
    if src.len() >= N - 1 {
        return Err(strgen.fatal(b"String too long for destination buffer"));
    }

    let dst = dst(&mut strgen.lang);
    dst[..src.len()].copy_from_slice(src);
    dst[src.len()] = 0;
    Ok(())
}

/// The names of a `gender` or `case` pragma and their number.
type Names<'a> = (&'a mut [[u8; CASE_GENDER_LEN as usize]], &'a mut u8);

/// The words of a `gender` or `case` pragma, each cut to its field and added to `names`.
fn read_names(
    consumer: &mut StringConsumer<'_>,
    kind: &str,
    strgen: &mut StrgenState<'_>,
    names: fn(&mut LanguagePackHeader) -> Names<'_>,
) -> Result<(), Fatal> {
    while let Some(s) = parse_word(consumer, strgen)? {
        let (names, count) = names(&mut strgen.lang);
        let max = names.len();
        let Some(name) = names.get_mut(usize::from(*count)) else {
            return Err(strgen.fatal(&message!["Too many ", kind, ", max ", max.to_string()]));
        };
        let len = s.len().min(name.len() - 1);
        name[..len].copy_from_slice(&s[..len]);
        *count += 1;
    }
    Ok(())
}

impl Source for FileSource {
    /// `std::getline`: a file that ends in a line end has no empty line after it.
    fn read_line(&mut self) -> Option<Vec<u8>> {
        let rest = &self.contents[self.position..];
        if rest.is_empty() {
            return None;
        }
        let line = rest.split(|&c| c == b'\n').next().unwrap_or(rest).to_vec();
        self.position = self.contents.len().min(self.position + line.len() + 1);
        Some(line)
    }

    fn handle_pragma(
        &mut self,
        str: &[u8],
        master: bool,
        data: &mut StringData,
        strgen: &mut StrgenState<'_>,
    ) -> Result<(), Fatal> {
        let mut consumer = StringConsumer::new(str);
        let name = consumer.read_until_char(b' ', SeparatorUsage::SKIP_ALL_SEPARATORS);
        match name {
            b"id" => {
                let id: u32 = consumer.read_integer_base(0, |msg| strgen.log_error(&msg))?;
                data.next_string_id = id as usize;
            }
            b"name" => strecpy(consumer.read_all(), strgen, |lang| &mut lang.name)?,
            b"ownname" => strecpy(consumer.read_all(), strgen, |lang| &mut lang.own_name)?,
            b"isocode" => strecpy(consumer.read_all(), strgen, |lang| &mut lang.isocode)?,
            b"textdir" => {
                let dir = consumer.read_all();
                strgen.lang.text_dir = match dir {
                    b"ltr" => TextDirection::TD_LTR,
                    b"rtl" => TextDirection::TD_RTL,
                    _ => return Err(strgen.fatal(&message!["Invalid textdir ", dir])),
                }
                .to_underlying();
            }
            b"digitsep" | b"digitsepcur" | b"decimalsep" => {
                let sep = consumer.read_all();
                let sep = if sep == b"{NBSP}" { NBSP } else { sep };
                strecpy(
                    sep,
                    strgen,
                    match name {
                        b"digitsep" => |lang| &mut lang.digit_group_separator,
                        b"digitsepcur" => |lang| &mut lang.digit_group_separator_currency,
                        _ => |lang| &mut lang.digit_decimal_separator,
                    },
                )?;
            }
            b"winlangid" => {
                let langid: i32 = consumer.read_integer_base(0, |msg| strgen.log_error(&msg))?;
                strgen.lang.winlangid = u16::try_from(langid).map_err(|_error| {
                    strgen.fatal(&message!["Invalid winlangid ", langid.to_string()])
                })?;
            }
            b"grflangid" => {
                let langid: i32 = consumer.read_integer_base(0, |msg| strgen.log_error(&msg))?;
                strgen.lang.newgrflangid = u8::try_from(langid)
                    .ok()
                    .filter(|&langid| langid < 0x7F)
                    .ok_or_else(|| {
                        strgen.fatal(&message!["Invalid grflangid ", langid.to_string()])
                    })?;
            }
            b"gender" => {
                if master {
                    return Err(strgen.fatal(b"Genders are not allowed in the base translation."));
                }
                read_names(&mut consumer, "genders", strgen, |lang| {
                    (&mut lang.genders, &mut lang.num_genders)
                })?;
            }
            b"case" => {
                if master {
                    return Err(strgen.fatal(b"Cases are not allowed in the base translation."));
                }
                read_names(&mut consumer, "cases", strgen, |lang| {
                    (&mut lang.cases, &mut lang.num_cases)
                })?;
            }
            _ => return handle_pragma(str, strgen),
        }
        Ok(())
    }
}

/// A line strgen rejects, with strgen's message.
#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    /// `_strgen.cur_line`, counted from 1.
    pub line: usize,
    /// The message strgen reports.
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// Keeps the first error of a run, and no warnings.
#[derive(Debug, Default)]
struct FirstError(Option<Error>);

impl Reports for FirstError {
    fn warning(&mut self, _at: Location<'_>, _msg: &[u8]) {}
    fn error(&mut self, at: Location<'_>, msg: &[u8]) {
        self.0.get_or_insert_with(|| Error {
            line: at.line,
            message: String::from_utf8_lossy(msg).into_owned(),
        });
    }
    fn fatal(&mut self, at: Location<'_>, msg: &[u8]) {
        self.error(at, msg);
    }
    fn log_error(&mut self, at: Location<'_>, msg: &[u8]) -> Result<(), Fatal> {
        self.error(at, msg);
        Err(Fatal)
    }
}

/// The names and IDs `HeaderWriter` writes.
struct StringIDs(Vec<(Vec<u8>, usize)>);

impl HeaderWriter for StringIDs {
    fn write_string_id(&mut self, name: &[u8], stringid: usize) {
        self.0.push((name.to_vec(), stringid));
    }
}

/// Compiles the master file `text` for `table::strings`: what strgen writes to `strings.h`.
///
/// Unlike the tool, this does not ask for `##name`, `##ownname` and `##isocode`.
///
/// # Errors
/// The first error or fatal error strgen would report, and a name that is not UTF-8, which strgen
/// writes but no Rust or C++ identifier can hold.
pub fn master_strings(text: &[u8]) -> Result<MasterStrings, Error> {
    let mut reports = FirstError::default();
    let mut strgen = StrgenState::new(&mut reports);
    let mut data = StringData::new(usize::from(TEXT_TAB_END));
    let mut reader = StringReader {
        source: FileSource::new(text.to_vec()),
        file: b"english.txt",
        master: true,
        translation: false,
    };
    let version = reader
        .parse_file(&mut data, &mut strgen)
        .and_then(|()| data.version(&mut strgen));
    let line = strgen.cur_line;
    if let Some(error) = reports.0 {
        return Err(error);
    }

    let mut ids = StringIDs(Vec::new());
    ids.write_header(&data);
    let ids = ids
        .0
        .into_iter()
        .map(|(name, id)| match String::from_utf8(name) {
            Ok(name) => Ok((name, id)),
            Err(error) => Err(Error {
                line,
                message: format!(
                    "String name '{}' at 0x{id:X} is not UTF-8",
                    String::from_utf8_lossy(error.as_bytes())
                ),
            }),
        })
        .collect::<Result<_, _>>()?;
    Ok(MasterStrings {
        ids,
        /* A fatal error has been reported, so it has returned above. */
        version: version.unwrap_or_default(),
    })
}

/// Writes a compiled language pack into a byte buffer, matching `LanguageFileWriter`.
struct LanguageVecWriter(Vec<u8>);

impl LanguageWriter for LanguageVecWriter {
    fn write_header(&mut self, header: &LanguagePackHeader) {
        self.0.extend_from_slice(&header.to_bytes());
    }

    fn write(&mut self, buffer: &[u8]) {
        self.0.extend_from_slice(buffer);
    }
}

/// `FileStringReader::ParseFile`: read a language file into `data` and verify that it supplies
/// `##name`, `##ownname` and `##isocode`, matching `strgen/strgen.cpp:94-100`.
///
/// # Errors
/// Returns [`Fatal`] if parsing reports a fatal error or required metadata pragmas are missing.
pub fn parse_language_file(
    contents: Vec<u8>,
    file: &[u8],
    master: bool,
    translation: bool,
    data: &mut StringData,
    strgen: &mut StrgenState<'_>,
) -> Result<(), Fatal> {
    StringReader {
        source: FileSource::new(contents),
        file,
        master,
        translation,
    }
    .parse_file(data, strgen)?;

    let lang = &strgen.lang;
    if lang.name[0] == 0 || lang.own_name[0] == 0 || lang.isocode[0] == 0 {
        return Err(strgen.fatal(b"Language must include ##name, ##ownname and ##isocode"));
    }
    Ok(())
}

/// Compiles `language` (`is_translation`: `false` for `english.txt`, `true` for a translation)
/// using `master` (`english.txt`) as reference into the `.lng` bytes `strgen` writes.
///
/// # Errors
/// The first error or fatal error strgen would report.
pub fn compile_language(
    master: &[u8],
    language: &[u8],
    file: &[u8],
    is_translation: bool,
) -> Result<Vec<u8>, Error> {
    let mut reports = FirstError::default();
    let mut strgen = StrgenState::new(&mut reports);
    let mut data = StringData::new(usize::from(TEXT_TAB_END));
    let parsed = parse_language_file(
        master.to_vec(),
        b"english.txt",
        true,
        false,
        &mut data,
        &mut strgen,
    )
    .and_then(|()| {
        data.free_translation();
        parse_language_file(
            language.to_vec(),
            file,
            false,
            is_translation,
            &mut data,
            &mut strgen,
        )
    });
    let mut writer = LanguageVecWriter(Vec::new());
    let written = parsed.and_then(|()| writer.write_lang(&data, &mut strgen));
    let line = strgen.cur_line;
    drop(strgen);
    if let Some(error) = reports.0 {
        return Err(error);
    }
    if written.is_err() {
        return Err(Error {
            line,
            message: "write_lang failed without reporting an error".to_owned(),
        });
    }
    writer.0.push(0);
    Ok(writer.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[(&str, usize)]) -> Vec<(String, usize)> {
        list.iter()
            .map(|&(name, id)| (name.to_owned(), id))
            .collect()
    }

    fn master_string_ids(text: &[u8]) -> Result<Vec<(String, usize)>, Error> {
        master_strings(text).map(|strings| strings.ids)
    }

    fn failure(text: impl AsRef<[u8]>) -> Error {
        master_string_ids(text.as_ref()).unwrap_err()
    }

    /// Expectations follow `HandleString`, the `id` pragma and `WriteHeader`: lines are trimmed,
    /// blank lines and `#`/`###` comments are skipped, `##` lines are pragmas, names are trimmed
    /// before the `:`, and the header lists IDs in ascending order with the highest one last.
    #[test]
    fn assigns_ids_as_strgen() {
        let text = "##name English (UK)\n\
                    ##id 0x0000\n\
                    STR_A   :a {STRING}\n\
                    ### STR_COMMENT :not a string\n\
                    # STR_OTHER_COMMENT :not a string\n\
                    \t STR_B\t: b \r\n\
                    \n\
                    ##plural 0\n\
                    ##id 0x10\n\
                    STR_C::c\n\
                    ##id   20\n\
                    STR_D :d\n\
                    ##id 0X8\n\
                    STR_E :\n";
        assert_eq!(
            master_string_ids(text.as_bytes()),
            Ok(ids(&[
                ("STR_A", 0),
                ("STR_B", 1),
                ("STR_E", 8),
                ("STR_C", 0x10),
                ("STR_D", 20),
                ("STR_LAST_STRINGID", 20),
            ]))
        );
    }

    /// `ReadIntegerBase(0)` parses a digit prefix; no digits or an out-of-range value is an error
    /// `LogError` makes fatal in strgen.
    #[test]
    fn id_pragma_reads_integer_prefix() {
        let id = |digits: &str| {
            master_string_ids(format!("##id {digits}\nSTR_A :a\n").as_bytes())
                .map(|ids| ids[0].clone())
        };
        assert_eq!(id("0x1fg"), Ok(("STR_A".to_owned(), 0x1F)));
        assert_eq!(id("42 junk"), Ok(("STR_A".to_owned(), 42)));
        assert_eq!(
            master_string_ids(b"##id 4294967295\n"),
            Ok(ids(&[("STR_LAST_STRINGID", 0)]))
        );
        for bad in ["junk", "0x", "-1", ""] {
            assert!(
                id(bad)
                    .unwrap_err()
                    .message
                    .starts_with("Cannot parse integer")
            );
        }
        assert!(
            id("4294967296")
                .unwrap_err()
                .message
                .starts_with("Integer out of range")
        );
        assert_eq!(
            failure("STR_A :a\n##id junk\nSTR_B :b\n"),
            Error {
                line: 2,
                message: "Cannot parse integer: ''+'junk'".to_owned()
            }
        );
        assert_eq!(failure("##id 4294967296\n").line, 1);
    }

    /// strgen reads bytes: comments are never decoded, and `DecodeUtf8` accepts an encoded
    /// surrogate (`ED A0 80`, U+D800) in a value. Invalid UTF-8 in a value is fatal.
    #[test]
    fn reads_bytes_as_strgen() {
        assert_eq!(
            master_string_ids(b"# \xFF comment\nSTR_A :\xED\xA0\x80\n"),
            Ok(ids(&[("STR_A", 0), ("STR_LAST_STRINGID", 0)]))
        );
        assert_eq!(
            failure(b"STR_A :a\xFF\n").message,
            "Invalid UTF-8 sequence in 'a\u{FFFD}'"
        );
        assert_eq!(
            failure(b"STR_A :\xC0\x80\n").message,
            "Invalid UTF-8 sequence in '\u{FFFD}\u{FFFD}'"
        );
        assert_eq!(
            failure(b"STR_\xFF :a\n").message,
            "String name 'STR_\u{FFFD}' at 0x0 is not UTF-8"
        );
    }

    /// `ParseFile` stops reading at `max_strings` and reports an error only at exactly that ID.
    #[test]
    fn stops_at_max_strings() {
        assert_eq!(
            master_string_ids(b"##id 0x20000\nSTR_A :a\n"),
            Ok(ids(&[("STR_LAST_STRINGID", 0)]))
        );
        assert_eq!(
            failure("##id 0xFFFF\nSTR_A :a\nSTR_B :b\n"),
            Error {
                line: 3,
                message: "Too many strings, maximum allowed is 65536".to_owned()
            }
        );
    }

    #[test]
    fn rejects_lines_strgen_rejects() {
        assert_eq!(
            failure("STR_A a\n"),
            Error {
                line: 1,
                message: "Line has no ':' delimiter".to_owned()
            }
        );
        assert_eq!(
            failure("STR_A :a\nSTR_A.case :a\n").message,
            "Cases in the base translation are not supported."
        );
        assert_eq!(
            failure("STR_A :a\n\nSTR_A :b\n"),
            Error {
                line: 3,
                message: "String name 'STR_A' is used multiple times".to_owned()
            }
        );
        assert_eq!(
            failure("STR_A :a\n##id 0\nSTR_B :b\n").message,
            "String ID 0x0 for 'STR_B' already in use by 'STR_A'"
        );
        assert_eq!(
            failure("STR_A :a\u{200B}\n").message,
            "Unwanted UTF-8 character U+200B in sequence 'a\u{200B}'"
        );
    }

    /// Reads zero for an unreadable integer and goes on, as the game does.
    #[derive(Default, Debug)]
    struct Continue(Vec<String>);

    impl Reports for Continue {
        fn warning(&mut self, at: Location<'_>, msg: &[u8]) {
            self.fatal(at, msg);
        }
        fn error(&mut self, at: Location<'_>, msg: &[u8]) {
            self.fatal(at, msg);
        }
        fn fatal(&mut self, _at: Location<'_>, msg: &[u8]) {
            self.0.push(String::from_utf8_lossy(msg).into_owned());
        }
        fn log_error(&mut self, at: Location<'_>, msg: &[u8]) -> Result<(), Fatal> {
            self.fatal(at, msg);
            Ok(())
        }
    }

    /// Drops the language.
    struct Discard;

    impl LanguageWriter for Discard {
        fn write_header(&mut self, _header: &LanguagePackHeader) {}
        fn write(&mut self, _buffer: &[u8]) {}
    }

    /// The result and messages of compiling a master file, and its plural form.
    fn compile(text: &str) -> (Result<(), Fatal>, Vec<String>, u8) {
        let mut reports = Continue::default();
        let mut strgen = StrgenState::new(&mut reports);
        let mut data = StringData::new(1);
        let mut reader = StringReader {
            source: FileSource::new(text.as_bytes().to_vec()),
            file: b"english.txt",
            master: true,
            translation: false,
        };
        let result = reader
            .parse_file(&mut data, &mut strgen)
            .and_then(|()| Discard.write_lang(&data, &mut strgen));
        let plural_form = strgen.lang.plural_form;
        (result, reports.0, plural_form)
    }

    /// A plural or gender index past the 32 parameters, for which the original reads past its
    /// array, is the error it has elsewhere for the same index.
    #[test]
    fn choice_index_past_the_parameters_is_an_error() {
        for command in ["P", "G"] {
            assert_eq!(
                compile(&format!("STR_A :{{NUM}}{{{command} 40 a b}}\n")),
                (Err(Fatal), vec!["invalid argidx 40".to_owned()], 0)
            );
        }
    }

    /// Where `LogError` returns, as in the game, an unreadable plural form is form 0.
    #[test]
    fn unreadable_integer_is_zero_where_the_run_goes_on() {
        assert_eq!(
            compile("##plural 3\n##plural junk\nSTR_A :a\n"),
            (
                Ok(()),
                vec!["Cannot parse integer: ''+'junk'".to_owned()],
                0
            )
        );
    }

    #[test]
    fn compile_language_writes_valid_header_and_trailing_nul() {
        let master = b"##name English (UK)\n##ownname English (UK)\n##isocode en_GB\n\
                       ##plural 0\n##id 0x0000\nSTR_A :Hello\n";
        let trans = b"##name Test\n##ownname Test\n##isocode he_IL\n##textdir rtl\n\
                      ##plural 0\nSTR_A :Shalom\n";
        let english =
            compile_language(master, master, b"english.txt", false).expect("compile english");
        let hebrew = compile_language(master, trans, b"hebrew.txt", true).expect("compile hebrew");
        for (bytes, iso) in [(&english, b"en_GB"), (&hebrew, b"he_IL")] {
            assert_eq!(bytes.last(), Some(&0));
            let header = LanguagePackHeader::from_bytes(bytes).expect("valid header");
            assert!(header.isocode.starts_with(iso));
            assert!(bytes.len() > LanguagePackHeader::SIZE);
        }

        // A master missing required metadata must fail before parsing the translation, even if
        // the translation supplies its own `##name`, `##ownname` and `##isocode`.
        let malformed_master = b"##name English (UK)\n##ownname English (UK)\n\
                                 ##plural 0\n##id 0x0000\nSTR_A :Hello\n";
        let err = compile_language(malformed_master, trans, b"hebrew.txt", true)
            .expect_err("master without ##isocode must fail");
        assert_eq!(
            err.message,
            "Language must include ##name, ##ownname and ##isocode"
        );
    }
}
