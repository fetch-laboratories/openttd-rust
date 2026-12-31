/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The names of signs that command the view of the title screen.

/// Whether the byte matches `\s`.
const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Whether the byte matches `[-+A-Z0-9]`, without regard to case.
const fn is_flag(byte: u8) -> bool {
    matches!(byte, b'-' | b'+') || byte.is_ascii_alphanumeric()
}

/// How many bytes from `at` on match.
fn run(name: &[u8], at: usize, matches: impl Fn(u8) -> bool) -> usize {
    name[at..].iter().take_while(|&&byte| matches(byte)).count()
}

/// The three groups of `^T\s*([0-9]+)\s*([-+A-Z0-9]+)\s*([0-9]+)` in a name, without regard to
/// case: T, spaces, integer, spaces, flags, spaces, integer. Each is as long as the ones after it
/// allow, as a regular expression has it.
pub(super) fn sign_groups(name: &[u8]) -> Option<[&[u8]; 3]> {
    let digit = |byte: u8| byte.is_ascii_digit();

    if !name.first()?.eq_ignore_ascii_case(&b'T') {
        return None;
    }
    let first = 1 + run(name, 1, is_blank);
    for first_end in (first + 1..=first + run(name, first, digit)).rev() {
        let flags = first_end + run(name, first_end, is_blank);
        for flags_end in (flags + 1..=flags + run(name, flags, is_flag)).rev() {
            let last = flags_end + run(name, flags_end, is_blank);
            let length = run(name, last, digit);
            if length > 0 {
                return Some([
                    &name[first..first_end],
                    &name[flags..flags_end],
                    &name[last..last + length],
                ]);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::sign_groups;

    /// The expected groups follow from the greedy groups of the pattern, each of which gives
    /// characters back until the rest matches.
    #[test]
    fn the_groups_are_those_of_the_regular_expression() {
        let cases: [(&[u8], Option<[&str; 3]>); 9] = [
            (b"T1L5000", Some(["1", "L500", "0"])),
            (b"T 1 L 5", Some(["1", "L", "5"])),
            (b"t12 5000", Some(["12", "500", "0"])),
            (b"T12 5", Some(["1", "2", "5"])),
            (b"T1 C 5x", Some(["1", "C", "5"])),
            (b" T1 C 5", None),
            (b"T1C", None),
            (b"T1 5L", None),
            (b"T1\xC2\xA0C 5", None),
        ];
        for (name, expected) in cases {
            let expected = expected.map(|groups| groups.map(str::as_bytes));
            assert_eq!(sign_groups(name), expected, "{}", name.escape_ascii());
        }
    }
}
