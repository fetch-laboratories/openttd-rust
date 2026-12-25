/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the line ends of a written file, which only Windows changes, and of saves that fail.

use super::*;
use crate::ini_type::{
    openttd_rust_ini_group_create_item, openttd_rust_ini_load_file_get_or_create_group,
};
use crate::test_kit::TestDir;

/// A file with the group "g" and its item "a", which has no value.
#[expect(unsafe_code, reason = "fills a file through the exports C++ calls")]
fn ini() -> IniLoadFile {
    let mut ini = IniLoadFile::default();
    // SAFETY: The names are literals, and the group is one the file holds.
    unsafe {
        let group = openttd_rust_ini_load_file_get_or_create_group(&mut ini, ByteSpan::of(b"g"));
        openttd_rust_ini_group_create_item(&mut *group, ByteSpan::of(b"a"));
    }
    ini
}

fn contents(name: &[u8]) -> Vec<u8> {
    std::fs::read(ottd2fs(name)).expect("the file")
}

#[test]
fn a_saved_file_has_the_line_ends_of_the_system() {
    let dir = TestDir::new();
    let name = dir.write("a.cfg", b"old");
    assert!(save_to_disk(&ini(), &name));
    let expected: &[u8] = if cfg!(windows) {
        b"\r\n[g]\r\na = \r\n"
    } else {
        b"\n[g]\na = \n"
    };
    assert_eq!(contents(&name), expected);
    assert!(!ottd2fs(&dir.name("a.cfg.new")).exists());
}

#[test]
fn a_file_that_cannot_be_made_fails_the_save() {
    let dir = TestDir::new();
    assert!(!save_to_disk(&ini(), &dir.name("missing/a.cfg")));
}

/// A full disk: the text stays in the runtime's buffer until the file is closed.
#[cfg(target_os = "linux")]
#[test]
fn a_write_that_fails_at_the_close_keeps_the_old_file() {
    let dir = TestDir::new();
    let name = dir.write("a.cfg", b"old");
    std::os::unix::fs::symlink("/dev/full", ottd2fs(&dir.name("a.cfg.new"))).expect("the link");
    assert!(!save_to_disk(&ini(), &name));
    assert_eq!(contents(&name), b"old");
}

#[test]
fn a_failed_rename_is_logged_and_still_a_success() {
    let dir = TestDir::new();
    // A folder that is not empty takes the place of the file.
    dir.write("a.cfg/inside", b"");
    let name = dir.name("a.cfg");
    crate::debug::tests::take();
    assert!(save_to_disk(&ini(), &name));
    let printed = crate::debug::tests::take();
    assert_eq!(printed.len(), 1);
    let text = String::from_utf8_lossy(&printed[0].2);
    assert!(text.contains("failed; configuration not saved: "), "{text}");
    assert!(!text.contains("os error"), "{text}");
}
