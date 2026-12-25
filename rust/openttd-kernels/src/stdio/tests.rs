/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of opening, reading and naming files through the C runtime.

use super::*;
use crate::test_kit::TestDir;

#[test]
fn a_file_reads_and_seeks_from_its_position() {
    let dir = TestDir::new();
    let name = dir.write("a", b"0123456789");
    let mut file = FileHandle::open(&name, b"rb").expect("the file");
    assert_eq!(file.seek(4, SEEK_SET), 0);
    let mut buffer = [0; 4];
    assert_eq!(file.read(&mut buffer), 4);
    assert_eq!((&buffer, file.tell()), (b"4567", 8));
    // A read across the end is short, and the next one reads nothing.
    assert_eq!(file.read(&mut buffer), 2);
    assert_eq!(file.read(&mut buffer), 0);
    // An offset that wraps moves back from the end, as the original's size_t does.
    assert_eq!(file.seek(3_usize.wrapping_neg(), SEEK_END), 0);
    assert_eq!(file.tell(), 7);
    assert_eq!(file.seek(1, SEEK_CUR), 0);
    assert_eq!(file.tell(), 8);
    // A position before the start is refused.
    assert_ne!(file.seek(1_usize.wrapping_neg(), SEEK_SET), 0);
}

#[test]
fn a_missing_file_does_not_open_and_a_name_ends_at_a_nul() {
    let dir = TestDir::new();
    assert!(FileHandle::open(&dir.name("missing"), b"rb").is_none());
    // A write to a file that is open for reading fails without an error of its own.
    let mut name = dir.write("a", b"x");
    let mut file = FileHandle::open(&name, b"rb").expect("the file");
    assert_eq!(file.write(b"y"), 0);
    name.extend_from_slice(b"\0ignored");
    assert!(FileHandle::open(&name, b"rb").is_some());
    assert!(ottd2fs(&name).ends_with("a"));
}

#[test]
fn text_mode_is_the_runtimes() {
    let dir = TestDir::new();
    let name = dir.name("text");
    let mut file = FileHandle::open(&name, b"wt").expect("a new file");
    assert_eq!(file.write(b"a\n"), 2);
    drop(file);
    let expected: &[u8] = if cfg!(windows) { b"a\r\n" } else { b"a\n" };
    assert_eq!(std::fs::read(ottd2fs(&name)).expect("the file"), expected);
}

#[test]
fn names_outside_ascii_round_trip() {
    let name = "h\u{e9}t \u{1f682}.grf".as_bytes();
    assert_eq!(fs2ottd(ottd2fs(name).as_os_str()), name);
    // A malformed byte is kept where names are bytes; Windows replaces it.
    let malformed = b"a\xffb";
    let expected: &[u8] = if cfg!(windows) {
        "a\u{fffd}b".as_bytes()
    } else {
        malformed
    };
    assert_eq!(fs2ottd(ottd2fs(malformed).as_os_str()), expected);
}
