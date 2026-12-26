/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The widget IDs of `src/widgets/*.h` as Rust constants, which `widgets.rs` includes. A window
//! that is still C++ and the scripts read the headers, so both languages have one source.
//!
//! Each enumerator becomes a constant of its name, with its own value or that of the enumerator
//! before it plus one. A line that is not known here is an error.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The value that a header writes with a cast, and its Rust form.
const CAST: (&str, &str) = ("to_underlying(ZoomLevel::Max)", "ZOOM_LEVEL_MAX");

/// Leave out the comments of a header.
fn without_comments(header: &str) -> Result<String, String> {
    let mut code = String::new();
    let mut rest = header;
    while let Some((before, comment)) = rest.split_once("/*") {
        code.push_str(before);
        rest = comment.split_once("*/").ok_or("an open comment")?.1;
    }
    code.push_str(rest);
    let lines = code
        .lines()
        .map(|line| line.split("//").next().unwrap_or(line));
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// Write the constants of one enumeration, whose text is `Name : WidgetID { .. }`.
fn write_enum(source: &mut String, text: &str, file: &str) -> Result<(), String> {
    let (name, body) = text
        .split_once(": WidgetID {")
        .ok_or("an enumeration that is not of widget IDs")?;
    let (body, _) = body.split_once('}').ok_or("an open enumeration")?;
    let mut previous: Option<&str> = None;
    for enumerator in body
        .split(',')
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        let (id, value) = match enumerator.split_once('=') {
            Some((id, value)) => (id.trim(), value.trim().replace(CAST.0, CAST.1)),
            None => {
                let value = previous.map_or("0".to_owned(), |previous| format!("{previous} + 1"));
                (enumerator, value)
            }
        };
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("the enumerator {id:?}"));
        }
        writeln!(
            source,
            "/// `{id}` of `{}` (`widgets/{file}`).\npub const {id}: WidgetID = {value};",
            name.trim()
        )
        .map_err(|error| error.to_string())?;
        previous = Some(id);
    }
    Ok(())
}

/// The constants of every header of a folder.
pub fn constants(folder: &Path) -> Result<String, String> {
    let text = |error: std::io::Error| error.to_string();
    let entries = std::fs::read_dir(folder).map_err(text)?;
    let mut headers = entries
        .map(|entry| entry.map(|entry| entry.path()).map_err(text))
        .collect::<Result<Vec<PathBuf>, _>>()?;
    headers.retain(|path| path.extension().is_some_and(|extension| extension == "h"));
    headers.sort();
    let mut source = String::new();
    for path in headers {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let code = without_comments(&std::fs::read_to_string(&path).map_err(text)?)?;
        for text in code.split("\nenum ").skip(1) {
            write_enum(&mut source, text, &file).map_err(|error| format!("{file}: {error}"))?;
        }
    }
    Ok(source)
}
