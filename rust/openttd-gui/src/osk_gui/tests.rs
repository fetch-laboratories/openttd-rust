/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The mark of an invalid key, which no configuration file can hold: reading one replaces the
//! character. Expected values are written out from the original's `GetKeyboardLayout`.

use super::read_keyboard_layout;

/// The keys that a layout lacks are spaces. A character that cannot be printed is a space too, and the
/// five lines name it by a mark under its place.
#[test]
fn an_invalid_key_is_a_space_and_gets_a_mark() {
    let normal = "a\u{7}\u{e9}".as_bytes().to_vec();
    let caps = b"AB".to_vec();
    let (keys, lines) = read_keyboard_layout(&[normal, caps.clone()]);
    assert_eq!(keys[0][..4], [0x61, 0x20, 0xE9, 0x20]);
    assert_eq!(keys[1][..4], [0x41, 0x42, 0x20, 0x20]);
    assert_eq!((keys[0][49], keys[1][49]), (0x20, 0x20));

    let lines = lines.expect("a key is invalid");
    let marks = format!("{}^{}", " ".repeat(19), " ".repeat(48));
    let expected = [
        "The keyboard layout you selected contains invalid chars. Please check those chars marked with ^.",
        "Normal keyboard:  a\u{7}\u{e9}",
        &marks,
        "Caps Lock:        AB",
        &" ".repeat(68),
    ];
    assert_eq!(lines, expected.map(|line| line.as_bytes().to_vec()));

    // A short layout alone is quite normal.
    assert_eq!(read_keyboard_layout(&[caps.clone(), caps]).1, None);
}
