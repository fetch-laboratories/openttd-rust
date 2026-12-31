/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the text file window takes of Markdown: the links in a line, and the names of headings.

use std::ops::Range;

/// `HyperlinkType`: types of link we support in markdown files.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HyperlinkType(u8);

impl HyperlinkType {
    /// Internal link, or "anchor" in HTML language.
    pub(super) const INTERNAL: Self = Self(0);
    /// Link to an external website.
    pub(super) const WEB: Self = Self(1);
    /// Link to a local file.
    pub(super) const FILE: Self = Self(2);
    /// Unknown link.
    pub(super) const UNKNOWN: Self = Self(3);
}

/// `ClassifyHyperlink`: classify the type of hyperlink the destination describes. `trusted` is
/// whether we trust the content of this file.
pub(super) fn classify_hyperlink(destination: &[u8], trusted: bool) -> HyperlinkType {
    if destination.starts_with(b"#") {
        return HyperlinkType::INTERNAL;
    }

    // Only allow external / internal links for sources we trust.
    if !trusted {
        return HyperlinkType::UNKNOWN;
    }

    if destination.starts_with(b"http://") || destination.starts_with(b"https://") {
        return HyperlinkType::WEB;
    }
    if destination.starts_with(b"./") {
        return HyperlinkType::FILE;
    }
    HyperlinkType::UNKNOWN
}

/// `MakeAnchorSlug`: create a valid slug for the anchor of a line.
pub(super) fn make_anchor_slug(line: &[u8]) -> Vec<u8> {
    let mut r = b"#".to_vec();
    let mut state = 0;
    for &c in line {
        if state == 0 {
            // State 0: Skip leading hashmarks and spaces.
            if c == b'#' || c == b' ' {
                continue;
            }
            state = 1;
        }
        if state == 2 {
            // State 2: Wait for a non-space/dash character.
            // When found, output a dash and that character.
            if c == b' ' || c == b'-' {
                continue;
            }
            r.push(b'-');
            state = 1;
        }
        // State 1: Normal text.
        // Lowercase alphanumerics,
        // spaces and dashes become dashes,
        // everything else is removed.
        if c.is_ascii_alphanumeric() {
            r.push(c.to_ascii_lowercase());
        } else if c == b' ' || c == b'-' {
            state = 2;
        }
    }

    r
}

/// Where a link is in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FoundLink {
    /// Where the link begins, with its `[`.
    pub(super) start: usize,
    /// The text that stands for it.
    pub(super) text: Range<usize>,
    /// Where it leads.
    pub(super) destination: Range<usize>,
    /// Where the rest of the line begins, behind its `)`.
    pub(super) end: usize,
}

/// The first match at or behind `from` of `_markdown_link_regex`, `\[(.+?)\]\((.+?)\)`. The line has
/// no newline or carriage return, so `.` is any byte.
pub(super) fn next_link(line: &[u8], from: usize) -> Option<FoundLink> {
    (from..line.len()).find_map(|start| {
        if line[start] != b'[' {
            return None;
        }
        // Each group has at least one byte, and ends as early as it can.
        let text = start + 1;
        let rest = line.get(text + 1..)?;
        let text_end = text + 1 + rest.windows(2).position(|pair| pair == b"](")?;
        let destination = text_end + 2;
        let rest = line.get(destination + 1..)?;
        let destination_end = destination + 1 + rest.iter().position(|&c| c == b')')?;
        Some(FoundLink {
            start,
            text: text..text_end,
            destination: destination..destination_end,
            end: destination_end + 1,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text and the destination of each link of a line, and what is left of the line.
    fn links(line: &str) -> (Vec<(&str, &str)>, String) {
        let (mut found, mut left) = (Vec::new(), String::new());
        let mut from = 0;
        while let Some(link) = next_link(line.as_bytes(), from) {
            left += &line[from..link.start];
            found.push((&line[link.text], &line[link.destination]));
            from = link.end;
        }
        left += &line[from..];
        (found, left)
    }

    /// A line, the text and the destination of each link in it, and what is left of the line.
    type Case = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
    );

    /// Worked out from `\[(.+?)\]\((.+?)\)`, in which `.+?` takes one byte or more, as few as do.
    #[test]
    fn links_are_the_matches_of_the_original_expression() {
        let cases: &[Case] = &[
            ("", &[], ""),
            ("no link", &[], "no link"),
            ("[", &[], "["),
            ("a [b](c) d", &[("b", "c")], "a  d"),
            ("[a](b)[c](d)", &[("a", "b"), ("c", "d")], ""),
            (
                "[a](b) mail [m](mailto:x) [c](./d)",
                &[("a", "b"), ("m", "mailto:x"), ("c", "./d")],
                " mail  ",
            ),
            // A group is never empty, so an empty pair is part of a longer group.
            ("[](a)", &[], "[](a)"),
            ("[](a) [b](c)", &[("](a) [b", "c")], ""),
            ("[a]()", &[], "[a]()"),
            ("[a]() (b)", &[("a", ") (b")], ""),
            ("[a [b] c](d)", &[("a [b] c", "d")], ""),
            ("[[a]](b)", &[("[a]", "b")], ""),
            ("[a] (b) [c](d)", &[("a] (b) [c", "d")], ""),
            ("[a](b", &[], "[a](b"),
            ("[a](b [c](d)", &[("a", "b [c](d")], ""),
            ("[a](b(c))", &[("a", "b(c")], ")"),
        ];
        for &(line, expected, left) in cases {
            assert_eq!(links(line), (expected.to_vec(), left.to_owned()), "{line}");
        }
    }

    #[test]
    fn only_a_trusted_text_links_to_others() {
        for (destination, trusted, untrusted) in [
            ("#a", HyperlinkType::INTERNAL, HyperlinkType::INTERNAL),
            ("http://a", HyperlinkType::WEB, HyperlinkType::UNKNOWN),
            ("https://a", HyperlinkType::WEB, HyperlinkType::UNKNOWN),
            ("./a", HyperlinkType::FILE, HyperlinkType::UNKNOWN),
            ("../a", HyperlinkType::UNKNOWN, HyperlinkType::UNKNOWN),
        ] {
            assert_eq!(classify_hyperlink(destination.as_bytes(), true), trusted);
            assert_eq!(classify_hyperlink(destination.as_bytes(), false), untrusted);
        }
    }

    #[test]
    fn a_slug_has_letters_digits_and_single_dashes() {
        for (line, slug) in [
            ("# Heading", "#heading"),
            ("## # Two  words -- and 3", "#two-words-and-3"),
            ("### 1.0) Fonts, (for) text!", "#10-fonts-for-text"),
            ("#-A", "#-a"),
            ("# Über größe", "#ber-gre"),
            ("# End -", "#end"),
            ("# End - !", "#end-"),
            ("#", "#"),
        ] {
            let made = make_anchor_slug(line.as_bytes());
            assert_eq!(String::from_utf8_lossy(&made), slug, "{line}");
        }
    }
}
