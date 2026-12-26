// © 2016 and later: Unicode, Inc. and others.
// License & terms of use: http://www.unicode.org/copyright.html
/*
 *******************************************************************************
 *
 *   Copyright (C) 1999-2016, International Business Machines
 *   Corporation and others.  All Rights Reserved.
 *
 *******************************************************************************
 *   file name:  scrptrun.cpp
 *
 *   created on: 10/17/2001
 *   created by: Eric R. Mader
 */

//! `ScriptRun` (`3rdparty/icu/scriptrun.cpp`): the runs of a text whose characters are of one
//! script.
//!
//! A translation of ICU's code, under the licence in `scriptrun/LICENSE`.

/// `UScriptCode`: ICU's number of a script.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UScriptCode(pub(crate) i32);
impl UScriptCode {
    /// `USCRIPT_COMMON`.
    const USCRIPT_COMMON: Self = Self(0);
    /// `USCRIPT_INHERITED`.
    const USCRIPT_INHERITED: Self = Self(1);
}

/// `pairedChars`: each opening character, followed by the one that closes it.
static PAIRED_CHARS: [u32; 34] = [
    0x0028, 0x0029, // ascii paired punctuation
    0x003c, 0x003e, //
    0x005b, 0x005d, //
    0x007b, 0x007d, //
    0x00ab, 0x00bb, // guillemets
    0x2018, 0x2019, // general punctuation
    0x201c, 0x201d, //
    0x2039, 0x203a, //
    0x3008, 0x3009, // chinese paired punctuation
    0x300a, 0x300b, //
    0x300c, 0x300d, //
    0x300e, 0x300f, //
    0x3010, 0x3011, //
    0x3014, 0x3015, //
    0x3016, 0x3017, //
    0x3018, 0x3019, //
    0x301a, 0x301b, //
];

/// `ParenStackEntry`: an open character that has not been closed.
#[derive(Clone, Copy, Debug)]
struct ParenStackEntry {
    /// Its index in [`PAIRED_CHARS`].
    pair_index: usize,
    /// The script of the text around it.
    script_code: UScriptCode,
}

/// `ScriptRun`: iterates over the script runs of a text.
#[derive(Debug)]
pub(crate) struct ScriptRun<'a> {
    /// The text in UTF-16.
    char_array: &'a [u16],
    /// `uscript_getScript`: the script of a character.
    get_script: fn(u32) -> UScriptCode,
    /// Where the last run ended.
    script_end: usize,
    /// The open characters. The original has room for 128 and writes past them.
    paren_stack: Vec<ParenStackEntry>,
}

impl<'a> ScriptRun<'a> {
    /// `ScriptRun(chars, length)`, with the function that gives the script of a character.
    pub(crate) const fn new(char_array: &'a [u16], get_script: fn(u32) -> UScriptCode) -> Self {
        Self {
            char_array,
            get_script,
            script_end: 0,
            paren_stack: Vec::new(),
        }
    }
}

/// `sameScript`.
fn same_script(script_one: UScriptCode, script_two: UScriptCode) -> bool {
    script_one <= UScriptCode::USCRIPT_INHERITED
        || script_two <= UScriptCode::USCRIPT_INHERITED
        || script_one == script_two
}

impl Iterator for ScriptRun<'_> {
    /// `getScriptEnd()` and `getScriptCode()` of the run; it starts where the one before ended.
    type Item = (usize, UScriptCode);

    fn next(&mut self) -> Option<Self::Item> {
        // used to find the first new open character
        let mut start_sp = self.paren_stack.len();

        // if we've fallen off the end of the text, we're done
        if self.script_end >= self.char_array.len() {
            return None;
        }

        let mut script_code = UScriptCode::USCRIPT_COMMON;

        while let Some(&high) = self.char_array.get(self.script_end) {
            let mut ch = u32::from(high);
            let mut length = 1;

            // if the character is a high surrogate and it's not the last one
            // in the text, see if it's followed by a low surrogate
            if let 0xD800..=0xDBFF = high
                && let Some(&low @ 0xDC00..=0xDFFF) = self.char_array.get(self.script_end + 1)
            {
                // if it is followed by a low surrogate,
                // consume it and form the full character
                ch = (ch - 0xD800) * 0x0400 + u32::from(low) - 0xDC00 + 0x10000;
                length = 2;
            }

            let mut sc = (self.get_script)(ch);

            // Paired character handling:
            //
            // if it's an open character, push it onto the stack.
            // if it's a close character, find the matching open on the
            // stack, and use that script code. Any non-matching open
            // characters above it on the stack will be poped.
            if let Ok(pair_index) = PAIRED_CHARS.binary_search(&ch) {
                if pair_index & 1 == 0 {
                    self.paren_stack.push(ParenStackEntry {
                        pair_index,
                        script_code,
                    });
                } else {
                    let pi = pair_index & !1;

                    while self
                        .paren_stack
                        .pop_if(|entry| entry.pair_index != pi)
                        .is_some()
                    {}

                    start_sp = start_sp.min(self.paren_stack.len());

                    if let Some(entry) = self.paren_stack.last() {
                        sc = entry.script_code;
                    }
                }
            }

            // the run ends before the character that breaks it,
            // which for a surrogate pair is before the high surrogate
            if !same_script(script_code, sc) {
                break;
            }

            if script_code <= UScriptCode::USCRIPT_INHERITED && sc > UScriptCode::USCRIPT_INHERITED
            {
                script_code = sc;

                // now that we have a final script code, fix any open
                // characters we pushed before we knew the script code.
                for entry in &mut self.paren_stack[start_sp..] {
                    entry.script_code = script_code;
                }
                start_sp = self.paren_stack.len();
            }
            self.script_end += length;
        }

        Some((self.script_end, script_code))
    }
}

#[cfg(test)]
mod tests {
    use super::{ScriptRun, UScriptCode};

    /// ICU's codes of the scripts in the texts below.
    const COMMON: UScriptCode = UScriptCode(0);
    const ARABIC: UScriptCode = UScriptCode(2);
    const CYRILLIC: UScriptCode = UScriptCode(8);
    const DESERET: UScriptCode = UScriptCode(9);
    const DEVANAGARI: UScriptCode = UScriptCode(10);
    const HAN: UScriptCode = UScriptCode(17);
    const HIRAGANA: UScriptCode = UScriptCode(20);
    const KATAKANA: UScriptCode = UScriptCode(22);
    const LATIN: UScriptCode = UScriptCode(25);

    /// `uscript_getScript` for the characters of the texts below.
    fn get_script(ch: u32) -> UScriptCode {
        match ch {
            0x0041..=0x005A | 0x0061..=0x007A => LATIN,
            0x0400..=0x04FF => CYRILLIC,
            0x0620..=0x064A => ARABIC,
            0x0900..=0x097F => DEVANAGARI,
            0x3041..=0x3096 => HIRAGANA,
            0x30A1..=0x30FA => KATAKANA,
            0x4E00..=0x9FFF => HAN,
            0x1_0400..=0x1_044F => DESERET,
            _ => COMMON,
        }
    }

    /// The text and the table of ICU's `srtest.cpp`.
    #[test]
    fn the_runs_of_icus_own_test() {
        let test_chars: [u16; 53] = [
            0x0020, 0x0946, 0x0939, 0x093F, 0x0928, 0x094D, 0x0926, 0x0940, 0x0020, //
            0x0627, 0x0644, 0x0639, 0x0631, 0x0628, 0x064A, 0x0629, 0x0020, //
            0x0420, 0x0443, 0x0441, 0x0441, 0x043A, 0x0438, 0x0439, 0x0020, //
            0x0045, 0x006E, 0x0067, 0x006C, 0x0069, 0x0073, 0x0068, 0x0020, //
            0x6F22, 0x5B75, 0x3068, 0x3072, 0x3089, 0x304C, 0x306A, 0x3068, //
            0x30AB, 0x30BF, 0x30AB, 0x30CA, //
            0xD801, 0xDC00, 0xD801, 0xDC01, 0xD801, 0xDC02, 0xD801, 0xDC03,
        ];
        let runs: Vec<_> = ScriptRun::new(&test_chars, get_script).collect();
        assert_eq!(
            runs,
            [
                (9, DEVANAGARI),
                (17, ARABIC),
                (25, CYRILLIC),
                (33, LATIN),
                (35, HAN),
                (41, HIRAGANA),
                (45, KATAKANA),
                (53, DESERET),
            ]
        );
    }

    /// A closing bracket belongs to the script before its opening one, at any depth. Only 128
    /// brackets have a place in the original.
    #[test]
    fn a_text_with_200_open_brackets_keeps_its_runs() {
        let text = format!("a{}\u{431}{}", "(".repeat(200), ")".repeat(200));
        let text: Vec<u16> = text.encode_utf16().collect();
        let runs: Vec<_> = ScriptRun::new(&text, get_script).collect();
        assert_eq!(runs, [(201, LATIN), (202, CYRILLIC), (402, LATIN)]);
    }
}
