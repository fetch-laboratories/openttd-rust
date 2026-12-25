/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tool to create computer readable (stand-alone) translation files (`strgen/strgen.cpp`).

use openttd_core::getoptdata::{GetOpt, GetOptData, OptionData, OptionDataType};
use openttd_core::language::LanguagePackHeader;
use openttd_core::strings_type::TEXT_TAB_END;
use openttd_strgen::strgen::FileSource;
use openttd_strgen::strgen_base::{
    Fatal, HeaderWriter, LanguageWriter, Location, Reports, StrgenState, StringData, StringReader,
};
use openttd_strgen::strgen_tables::{
    CMD_STRUCTS, CmdFlag, PLURAL_FORMS, PRAGMAS, ParseCmdProc, max_plural_forms,
};
use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Text as a C stream in text mode writes it: with `\r\n` line ends on Windows.
fn text_mode(text: &[u8]) -> Cow<'_, [u8]> {
    if cfg!(windows) {
        Cow::Owned(
            text.split(|&c| c == b'\n')
                .collect::<Vec<_>>()
                .join(&b"\r\n"[..]),
        )
    } else {
        Cow::Borrowed(text)
    }
}

/// `fmt::print(stdout, ...)`. A stream that cannot be written is ignored.
fn print(text: &[u8]) {
    io::stdout().write_all(&text_mode(text)).unwrap_or_default();
}

/// `fmt::print(stderr, ...)`. A stream that cannot be written is ignored.
fn print_error(text: &[u8]) {
    io::stderr().write_all(&text_mode(text)).unwrap_or_default();
}

/// `LINE_NUM_FMT(kind)`: a message as the compiler of the platform prints its own.
fn message_line(kind: &str, at: Location<'_>, msg: &[u8]) -> Vec<u8> {
    let line = at.line.to_string();
    if cfg!(target_env = "msvc") {
        [
            at.file,
            b" (",
            line.as_bytes(),
            b"): warning: ",
            msg,
            b" (",
            kind.as_bytes(),
            b")\n",
        ]
        .concat()
    } else {
        [
            at.file,
            b":",
            line.as_bytes(),
            b": ",
            kind.as_bytes(),
            b": ",
            msg,
            b"\n",
        ]
        .concat()
    }
}

/// What `StrgenFatalI` prints: the message, and for MSVC a line that ends the compilation.
fn fatal_lines(at: Location<'_>, msg: &[u8]) -> Vec<u8> {
    let mut lines = message_line("FATAL", at, msg);
    if cfg!(target_env = "msvc") {
        lines.extend(message_line("warning", at, b"language is not compiled"));
    }
    lines
}

/// Prints each message to the standard error stream, and ends the run on an unreadable integer.
#[derive(Debug)]
struct Console;

impl Reports for Console {
    fn warning(&mut self, at: Location<'_>, msg: &[u8]) {
        let kind = if at.translation { "info" } else { "warning" };
        print_error(&message_line(kind, at, msg));
    }

    fn error(&mut self, at: Location<'_>, msg: &[u8]) {
        print_error(&message_line("error", at, msg));
    }

    fn fatal(&mut self, at: Location<'_>, msg: &[u8]) {
        print_error(&fatal_lines(at, msg));
    }

    fn log_error(&mut self, at: Location<'_>, msg: &[u8]) -> Result<(), Fatal> {
        self.fatal(at, msg);
        Err(Fatal)
    }
}

/// A path given as bytes of the command line.
fn to_path(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    let path: &OsStr = std::os::unix::ffi::OsStrExt::from_bytes(bytes);
    #[cfg(not(unix))]
    let path = String::from_utf8_lossy(bytes).into_owned();
    PathBuf::from(AsRef::<OsStr>::as_ref(&path))
}

/// `path::generic_string`: the path with forward slashes.
fn generic_string(path: &Path) -> Vec<u8> {
    let mut text = path.as_os_str().as_encoded_bytes().to_vec();
    if cfg!(windows) {
        for c in &mut text {
            if *c == b'\\' {
                *c = b'/';
            }
        }
    }
    text
}

/// `FileStringReader`: read the strings of the file at `path` into `data`.
fn parse_file(
    path: &Path,
    master: bool,
    translation: bool,
    data: &mut StringData,
    strgen: &mut StrgenState<'_>,
) -> Result<(), Fatal> {
    StringReader {
        /* A file that cannot be read has no lines, as with the original's stream. */
        source: FileSource::new(fs::read(path).unwrap_or_default()),
        file: &generic_string(path),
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

/// `CompareFiles`: whether the files are equal, or neither exists.
fn compare_files(path1: &Path, path2: &Path) -> bool {
    fs::read(path1).ok() == fs::read(path2).ok()
}

/// `FileWriter`: yet another base class, for writing data to disk.
struct FileWriter {
    /// The stream to write all the output to; `None` when it is closed, or could not be opened.
    output_stream: Option<BufWriter<File>>,
    /// The file name we're writing to.
    path: PathBuf,
}

impl FileWriter {
    /// Open a file to write to.
    fn new(path: PathBuf) -> Self {
        Self {
            output_stream: File::create(&path).ok().map(BufWriter::new),
            path,
        }
    }

    /// Write to the stream, which ignores what it cannot write.
    fn write(&mut self, buffer: &[u8]) {
        if let Some(stream) = &mut self.output_stream {
            stream.write_all(buffer).unwrap_or_default();
        }
    }

    /// Finalise the writing.
    fn finalise(&mut self) {
        drop(self.output_stream.take());
    }
}

impl Drop for FileWriter {
    /// Make sure the file is closed.
    fn drop(&mut self) {
        /* If we weren't closed there was a fatal error, so remove the temporary file. */
        if self.output_stream.is_some() {
            self.finalise();
            fs::remove_file(&self.path).unwrap_or_default();
        }
    }
}

/// `HeaderFileWriter`: writes `strings.h`.
struct HeaderFileWriter {
    file: FileWriter,
    /// The real path we eventually want to write to.
    real_path: PathBuf,
    /// The previous string ID that was printed.
    prev: usize,
    total_strings: usize,
}

impl HeaderFileWriter {
    /// Open a file to write to.
    fn new(path: PathBuf) -> Self {
        let mut writer = Self {
            file: FileWriter::new(PathBuf::from("tmp.xxx")),
            real_path: path,
            prev: 0,
            total_strings: 0,
        };
        writer.write("/* This file is automatically generated. Do not modify */\n\n");
        writer.write("#ifndef TABLE_STRINGS_H\n");
        writer.write("#define TABLE_STRINGS_H\n");
        writer
    }

    /// Write to the file, which the original opens in text mode.
    fn write(&mut self, text: impl AsRef<[u8]>) {
        self.file.write(&text_mode(text.as_ref()));
    }

    /// Finalise writing the file.
    fn finalise(&mut self, data: &StringData, strgen: &mut StrgenState<'_>) -> Result<(), Fatal> {
        self.write(format!(
            "\n\
             static const uint LANGUAGE_PACK_VERSION     = 0x{:X};\n\
             static const uint LANGUAGE_MAX_PLURAL       = {};\n\
             static const uint LANGUAGE_MAX_PLURAL_FORMS = {};\n\
             static const uint LANGUAGE_TOTAL_STRINGS    = {};\n\
             \n",
            data.version(strgen)?,
            PLURAL_FORMS.len(),
            max_plural_forms(),
            self.total_strings
        ));

        self.write("#endif /* TABLE_STRINGS_H */\n");

        self.file.finalise();

        if compare_files(&self.file.path, &self.real_path) {
            /* files are equal. tmp.xxx is not needed */
            fs::remove_file(&self.file.path).unwrap_or_default(); // Just ignore the error
        } else if let Err(error) = fs::rename(&self.file.path, &self.real_path) {
            /* else rename tmp.xxx into filename */
            let error = error.to_string();
            /* error_code::message has no number after the text. */
            let error = error.split(" (os error").next().unwrap_or(&error);
            return Err(strgen.fatal(
                &[
                    b"rename(",
                    self.file.path.as_os_str().as_encoded_bytes(),
                    b", ",
                    self.real_path.as_os_str().as_encoded_bytes(),
                    b") failed: ",
                    error.as_bytes(),
                ]
                .concat(),
            ));
        }
        Ok(())
    }
}

impl HeaderWriter for HeaderFileWriter {
    fn write_string_id(&mut self, name: &[u8], stringid: usize) {
        if self.prev + 1 != stringid {
            self.write("\n");
        }
        self.write(
            [
                b"static const StringID ",
                name,
                format!(" = 0x{stringid:X};\n").as_bytes(),
            ]
            .concat(),
        );
        self.prev = stringid;
        self.total_strings += 1;
    }
}

/// `LanguageFileWriter`: class for writing a language to disk.
struct LanguageFileWriter(FileWriter);

impl LanguageFileWriter {
    /// Finalise writing the file.
    fn finalise(&mut self) {
        self.0.write(&[0]);
        self.0.finalise();
    }
}

impl LanguageWriter for LanguageFileWriter {
    fn write_header(&mut self, header: &LanguagePackHeader) {
        self.0.write(&header.to_bytes());
    }

    fn write(&mut self, buffer: &[u8]) {
        self.0.write(buffer);
    }
}

/// An option without a value.
const fn flag(id: u8, shortname: u8, longname: &'static [u8]) -> OptionData {
    OptionData {
        r#type: OptionDataType::ODF_NO_VALUE,
        id,
        shortname,
        longname,
    }
}

/// An option with a value.
const fn value(id: u8, shortname: u8, longname: &'static [u8]) -> OptionData {
    OptionData {
        r#type: OptionDataType::ODF_HAS_VALUE,
        id,
        shortname,
        longname,
    }
}

/// Options of strgen.
const OPTS: [OptionData; 9] = [
    flag(b'C', 0, b"-export-commands"),
    flag(b'L', 0, b"-export-plurals"),
    flag(b'P', 0, b"-export-pragmas"),
    flag(b't', b't', b"--todo"),
    flag(b'w', b'w', b"--warning"),
    flag(b'h', b'h', b"--help"),
    flag(b'h', b'?', b""),
    value(b's', b's', b"--source_dir"),
    value(b'd', b'd', b"--dest_dir"),
];

const HELP: &str = "strgen
 -t | --todo       replace any untranslated strings with '<TODO>'
 -w | --warning    print a warning for any untranslated strings
 -h | -? | --help  print this help message and exit
 -s | --source_dir search for english.txt in the specified directory
 -d | --dest_dir   put output file in the specified directory, create if needed
 -export-commands  export all commands and exit
 -export-plurals   export all plural forms and exit
 -export-pragmas   export all pragmas and exit
 Run without parameters and strgen will search for english.txt and parse it,
 creating strings.h. Passing an argument, strgen will translate that language
 file using english.txt as a reference and output <language>.lng.
";

/// `-export-commands`: print the table.
fn export_commands() {
    print(b"args\tflags\tcommand\treplacement\n");
    for cs in &CMD_STRUCTS {
        let flags = match cs.proc {
            ParseCmdProc::EmitGender => 'g', // Command needs number of parameters defined by number of genders
            ParseCmdProc::EmitPlural => 'p', // Command needs number of parameters defined by plural value
            ParseCmdProc::EmitSingleChar if cs.flags.test(CmdFlag::DontCount) => 'i', // Command may be in the translation when it is not in base
            ParseCmdProc::EmitSingleChar => '0', // Command needs no parameters
        };
        let replacement = if cs.cmd.contains("STRING") {
            "STRING"
        } else {
            cs.cmd
        };
        print(
            format!(
                "{}\t{flags}\t\"{}\"\t\"{replacement}\"\n",
                cs.consumes, cs.cmd
            )
            .as_bytes(),
        );
    }
}

/// `-export-plurals`: print the table.
fn export_plurals() {
    print(b"count\tdescription\tnames\n");
    for pf in &PLURAL_FORMS {
        print(
            format!(
                "{}\t\"{}\"\t{}\n",
                pf.plural_count, pf.description, pf.names
            )
            .as_bytes(),
        );
    }
}

/// `-export-pragmas`: print the table.
fn export_pragmas() {
    print(b"name\tflags\tdefault\tdescription\n");
    for [name, flags, default, description] in &PRAGMAS {
        print(format!("\"{name}\"\t{flags}\t\"{default}\"\t\"{description}\"\n").as_bytes());
    }
}

/// Compile `english.txt` in `src_dir` to `strings.h`, or with it as a reference each language
/// file in `arguments`, and return the exit code.
fn run(
    src_dir: &Path,
    dest_dir: &Path,
    arguments: &[&[u8]],
    strgen: &mut StrgenState<'_>,
) -> Result<u8, Fatal> {
    /* strgen has two modes of operation. If no (free) arguments are passed
     * strgen generates strings.h to the destination directory. If it is supplied
     * with a (free) parameter the program will translate that language to destination
     * directory. As input english.txt is parsed from the source directory */
    let input_path = src_dir.join("english.txt");
    let mut data = StringData::new(usize::from(TEXT_TAB_END));
    /* parse master file and check if target file is correct */
    parse_file(&input_path, true, false, &mut data, strgen)?;

    if arguments.is_empty() {
        if strgen.errors != 0 {
            return Ok(1);
        }

        /* write strings.h */
        /* The original's exception for a directory it cannot create, an empty name included,
         * ends the run without a message. */
        if dest_dir.as_os_str().is_empty() || fs::create_dir_all(dest_dir).is_err() {
            return Err(Fatal);
        }

        let mut writer = HeaderFileWriter::new(dest_dir.join("strings.h"));
        writer.write_header(&data);
        writer.finalise(&data, strgen)?;
        return Ok(u8::from(strgen.errors != 0));
    }

    for argument in arguments {
        data.free_translation();

        let lang_file = to_path(argument);
        let filename = lang_file.file_name().unwrap_or_default();
        let translation = filename != "english.txt";
        parse_file(&lang_file, false, translation, &mut data, strgen)?; // target file
        if strgen.errors != 0 {
            return Ok(1);
        }

        /* get the targetfile, strip any directories and append to destination path */
        let output_file = dest_dir.join(filename).with_extension("lng");

        let mut writer = LanguageFileWriter(FileWriter::new(output_file.clone()));
        writer.write_lang(&data, strgen)?;
        writer.finalise();

        /* if showing warnings, print a summary of the language */
        if strgen.show_warnings {
            let summary = format!(
                "{} warnings and {} errors for ",
                strgen.warnings, strgen.errors
            );
            let output_file = output_file.as_os_str().as_encoded_bytes();
            print(&[summary.as_bytes(), output_file, b"\n"].concat());
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    let mut src_dir = PathBuf::from(".");
    let mut dest_dir = PathBuf::new();
    let mut console = Console;
    let mut strgen = StrgenState::new(&mut console);

    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let params: Vec<_> = arguments.iter().map(|a| a.as_encoded_bytes()).collect();
    let mut mgo = GetOptData::new(&params, &OPTS);
    loop {
        match mgo.get_opt() {
            GetOpt::End => break,
            GetOpt::Option(b'C') => {
                export_commands();
                return ExitCode::SUCCESS;
            }
            GetOpt::Option(b'L') => {
                export_plurals();
                return ExitCode::SUCCESS;
            }
            GetOpt::Option(b'P') => {
                export_pragmas();
                return ExitCode::SUCCESS;
            }
            GetOpt::Option(b't') => strgen.annotate_todos = true,
            GetOpt::Option(b'w') => strgen.show_warnings = true,
            GetOpt::Option(b's') => src_dir = to_path(mgo.opt),
            GetOpt::Option(b'd') => dest_dir = to_path(mgo.opt),
            GetOpt::Option(_) => {
                print(HELP.as_bytes());
                return ExitCode::SUCCESS;
            }
            GetOpt::Error => {
                print_error(b"Invalid arguments\n");
                return ExitCode::SUCCESS;
            }
        }
    }

    if dest_dir.as_os_str().is_empty() {
        dest_dir.clone_from(&src_dir); // if dest_dir is not specified, it equals src_dir
    }

    match run(&src_dir, &dest_dir, mgo.arguments, &mut strgen) {
        Ok(code) => ExitCode::from(code),
        Err(Fatal) => ExitCode::from(2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `LINE_NUM_FMT` of each branch of `#ifdef _MSC_VER`, and the text mode of `strings.h` and
    /// the console on Windows, whose original build no comparison runs.
    #[test]
    fn messages_and_line_ends_follow_the_platform() {
        let at = Location {
            file: b"lang/x.txt",
            line: 7,
            translation: true,
        };
        let line = message_line("info", at, b"text\xFF");
        if cfg!(target_env = "msvc") {
            assert_eq!(line, b"lang/x.txt (7): warning: text\xFF (info)\n");
        } else {
            assert_eq!(line, b"lang/x.txt:7: info: text\xFF\n");
        }

        let fatal: &[u8] = if cfg!(target_env = "msvc") {
            b"lang/x.txt (7): warning: bad (FATAL)\n\
              lang/x.txt (7): warning: language is not compiled (warning)\n"
        } else {
            b"lang/x.txt:7: FATAL: bad\n"
        };
        assert_eq!(fatal_lines(at, b"bad"), fatal);

        let text = text_mode(b"a\n\nb\n");
        if cfg!(windows) {
            assert_eq!(&*text, b"a\r\n\r\nb\r\n");
        } else {
            assert_eq!(&*text, b"a\n\nb\n");
        }
    }
}
