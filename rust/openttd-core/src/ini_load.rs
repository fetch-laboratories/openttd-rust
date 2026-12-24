/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ini_load.cpp`: the reader of `*.ini` files, without the file and the records.
//!
//! [`IniReader`] interprets the lines and hands what it finds to an [`IniRecords`], so that the
//! game and the build tools share it.

use crate::byte_strings::{WHITESPACE_OR_NEWLINE, trim_view};
use crate::string_validation::str_make_valid;

/// `IniGroupType`: types of groups.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IniGroupType(u8);
impl IniGroupType {
    /// Values of the form "landscape = hilly".
    pub const IGT_VARIABLES: Self = Self(0);
    /// A list of values, separated by \n and terminated by the next group block.
    pub const IGT_LIST: Self = Self(1);
    /// A list of uninterpreted lines, terminated by the next group block.
    pub const IGT_SEQUENCE: Self = Self(2);
}

/// Where the reader puts what it reads: the records of an `IniLoadFile`, or a tool's own.
pub trait IniRecords {
    /// `CreateGroup(name)`, whose comment becomes `comment`: a new group, even where one of the
    /// name exists, that receives the items that follow. Returns its type.
    fn create_group(&mut self, name: &[u8], comment: Vec<u8>) -> IniGroupType;
    /// `CreateItem(name)` in the group made last, with its comment and its value; the name is
    /// not made valid yet.
    fn create_item(&mut self, name: &[u8], comment: Vec<u8>, value: Option<Vec<u8>>);
    /// `ReportFileError(message)`.
    fn report_file_error(&mut self, message: &[u8]);
}

/// The separators between a name and its value.
const KEY_PARAMETER_SEPARATORS: &[u8] = b"=\t ";

/// The state of `IniLoadFile::LoadFromDisk` between two lines.
#[derive(Debug, Default)]
pub struct IniReader {
    /// The type of the group that receives items; none before the first group.
    group: Option<IniGroupType>,
    /// The comments and empty lines since the last group or item.
    comment: Vec<u8>,
    /// The number of lines read.
    line: usize,
}

impl IniReader {
    /// Interpret the next line: the text one `fgets` left in the buffer, up to its first NUL.
    pub fn read_line(&mut self, buffer: &[u8], ini: &mut impl IniRecords) {
        self.line += 1;
        let line = trim_view(buffer, WHITESPACE_OR_NEWLINE);

        // Skip comments and empty lines outside IGT_SEQUENCE groups.
        if self.group != Some(IniGroupType::IGT_SEQUENCE)
            && matches!(line.first(), None | Some(b'#' | b';'))
        {
            self.comment.extend_from_slice(line);
            self.comment.push(b'\n');
            return;
        }

        // it's a group?
        if let Some(rest) = line.strip_prefix(b"[") {
            let end = rest.iter().position(|&c| c == b']');
            if end.is_none_or(|end| end + 1 != rest.len()) {
                self.report(ini, b"invalid group name '", line, b"'");
            }
            let group_name = &rest[..end.unwrap_or(rest.len())];
            self.group = Some(ini.create_group(group_name, std::mem::take(&mut self.comment)));
        } else if let Some(group) = self.group {
            if group == IniGroupType::IGT_SEQUENCE {
                // A sequence group, use the line as item name without further interpretation.
                ini.create_item(line, std::mem::take(&mut self.comment), None);
                return;
            }

            // find end of keyname
            let (key, rest) = if let Some(quoted) = line.strip_prefix(b"\"") {
                let (key, rest) = split_at_first(quoted, |c| c == b'"');
                (key, rest.strip_prefix(b"\"").unwrap_or(rest))
            } else {
                split_at_first(line, |c| KEY_PARAMETER_SEPARATORS.contains(&c))
            };

            // find start of parameter
            let (_, rest) = split_at_first(rest, |c| !KEY_PARAMETER_SEPARATORS.contains(&c));

            let value = if let Some(value) = rest.strip_prefix(b"\"") {
                // There is no escaping in our loader, so we just remove the first and last quote.
                Some(str_make_valid(value.strip_suffix(b"\"").unwrap_or(value)))
            } else if rest.is_empty() {
                // If the value was not quoted and empty, it must be nullptr
                None
            } else {
                Some(str_make_valid(rest))
            };

            // it's an item in an existing group
            ini.create_item(key, std::mem::take(&mut self.comment), value);
        } else {
            // it's an orphan item
            self.report(ini, b"'", line, b"' is outside of group");
        }
    }

    /// The comment after the last group or item: the file's own.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.comment
    }

    /// Report "ini [line]: ", `before`, `text` and `after`, with the bytes of `text` as they are.
    fn report(&self, ini: &mut impl IniRecords, before: &[u8], text: &[u8], after: &[u8]) {
        let place = format!("ini [{}]: ", self.line);
        ini.report_file_error(&[place.as_bytes(), before, text, after].concat());
    }
}

/// The bytes before the first that `separates`, and the rest from it on.
fn split_at_first(bytes: &[u8], separates: impl Fn(u8) -> bool) -> (&[u8], &[u8]) {
    let end = bytes.iter().position(|&c| separates(c));
    bytes.split_at(end.unwrap_or(bytes.len()))
}

#[cfg(test)]
mod tests {
    use super::{IniGroupType, IniReader, IniRecords};

    /// Records what the reader hands over, a line of text each.
    #[derive(Default)]
    struct Recorder(Vec<String>);

    impl IniRecords for Recorder {
        fn create_group(&mut self, name: &[u8], comment: Vec<u8>) -> IniGroupType {
            let (name, comment) = (name.escape_ascii(), comment.escape_ascii());
            self.0.push(format!("[{name}] {comment}"));
            if name.to_string() == "sequence" {
                IniGroupType::IGT_SEQUENCE
            } else {
                IniGroupType::IGT_VARIABLES
            }
        }
        fn create_item(&mut self, name: &[u8], comment: Vec<u8>, value: Option<Vec<u8>>) {
            let value = value.map(|value| value.escape_ascii().to_string());
            let (name, comment) = (name.escape_ascii(), comment.escape_ascii());
            self.0.push(format!("{name}={value:?} {comment}"));
        }
        fn report_file_error(&mut self, message: &[u8]) {
            self.0.push(format!("! {}", message.escape_ascii()));
        }
    }

    fn read(lines: &[&[u8]]) -> (Vec<String>, Vec<u8>) {
        let mut recorder = Recorder::default();
        let mut reader = IniReader::default();
        for line in lines {
            reader.read_line(line, &mut recorder);
        }
        (recorder.0, reader.finish())
    }

    /// The game never reads a sequence group and `settingsgen` meets no odd one, so no
    /// comparison with the original sees that a line which starts like a group ends it, and
    /// that comments and empty lines are items of it.
    #[test]
    fn a_sequence_group_keeps_its_lines_until_the_next_group() {
        let (read, rest) = read(&[
            b"; before\n",
            b"[sequence]\n",
            b"\n",
            b"  # \"a\" = b \n",
            b"[next] x\n",
            b"; after",
        ]);
        assert_eq!(
            read,
            [
                r"[sequence] ; before\n",
                "=None ",
                r##"# \"a\" = b=None "##,
                "! ini [5]: invalid group name \\'[next] x\\'",
                "[next] ",
            ]
        );
        assert_eq!(rest, b"; after\n");
    }
}
