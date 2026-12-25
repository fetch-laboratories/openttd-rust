/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The signatures are of texts that the library of the original wrote for these files, with a
//! key of the tests: the seed 00 01 02 ... 1F.

use super::{validate_signature_file, validate_signature_file_with};
use crate::debug::tests::take;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::services_assert::isolate_test;
use crate::test_kit::TestDir;

const KEY: [u8; 32] = [
    0x03, 0xa1, 0x07, 0xbf, 0xf3, 0xce, 0x10, 0xbe, 0x1d, 0x70, 0xdd, 0x18, 0xe7, 0x4b, 0xc0, 0x99,
    0x67, 0xe4, 0xd6, 0x30, 0x9b, 0xa5, 0x0d, 0x5f, 0x1d, 0xdc, 0x86, 0x64, 0x12, 0x55, 0x31, 0xb8,
];
/// The hash of the file `library`.
const HASH: &str = "2712366FB1B95694E40F9502A5BBF1A78CC582E8D1CF1DF0F5E3A4F673512943";
/// The signature of `files` with the checksum `1$HASH`.
const SIGNATURE: &str = "8302A6EFBDE43CE74FF76533FDF2400DABAE1B2FB00C9E03544FFAD53F3A8E4F\
                         3C53602ED6A9DF071C398ADAD2886E0432CFDA44ADA942B0C806B31CFE61A70B";

/// A signatures file of `a-social.so`. The library writes its `files` with sorted members, the
/// last of the repeated ones, other escapes, and more digits in the number.
fn signatures(checksum: &str, signature: &str) -> String {
    format!(
        r#"{{"signature": "1${signature}", "files": [{{"filename": "none", "filename": "a\u002dsocial.so", "checksum": "{checksum}", "size": 4.1752050594835e+78, "\u00e9": "\t\/"}}]}}"#
    )
}

/// Whether the file with `text` is valid for the test's key, and the lines it logs, without
/// their common start and with `<dir>` for the folder.
fn validate(dir: &TestDir, text: &str) -> (bool, Vec<String>) {
    let _paths = TestSearchPaths::new(&[dir]);
    let filename = dir.write("a-social.so.sig", text.as_bytes());
    take();
    let valid = validate_signature_file_with(&filename, &[[0; 32], KEY]);
    let folder = String::from_utf8(dir.name("")).expect("a UTF-8 folder");
    let lines = take()
        .into_iter()
        .map(|(category, level, line)| {
            assert_eq!((category.as_str(), level), ("misc", 0));
            let line = String::from_utf8(line).expect("a UTF-8 line");
            let line = line
                .strip_prefix("Failed to validate signature: ")
                .expect("the start of every line");
            line.replace(&folder, "<dir>/")
        })
        .collect();
    (valid, lines)
}

#[test]
fn a_signature_is_valid_for_the_text_of_the_library_and_the_files_it_names() {
    let dir = TestDir::new();
    dir.write("a-social.so", b"library");
    let checksum = format!("1${HASH}");
    let text = signatures(&checksum, SIGNATURE);
    assert_eq!(validate(&dir, &text), (true, vec![]));

    let refused = |text: &str, line: &str| {
        assert_eq!(validate(&dir, text), (false, vec![line.to_owned()]));
    };
    refused(
        &text.replace("u002d", "u002e"),
        "signature validation failed: <dir>/a-social.so.sig",
    );
    refused(
        &signatures(
            &checksum.to_lowercase(),
            "9432B3DBCC55412095D46D4C84C53F5D96E0A507994D6E635FF086882B4DD53A\
             061F151C7D19E680B492F3AEFEE665FA918E534B26AFCB3534ED0B45B716FD0F",
        ),
        "checksum mismatch for: <dir>/a-social.so",
    );
    refused(
        &signatures(
            &format!("2${HASH}"),
            "D6EC362D1323E2F148713AB38A897232671A98DD5A91388EA3517A5A808D42E1\
             2A16F183B7869D72BA8CA926B8EF3B0351DCB577E2F3B92E9A70F02C3741D50A",
        ),
        "unknown checksum version: <dir>/a-social.so",
    );
    dir.write("a-social.so", b"Library");
    refused(&text, "checksum mismatch for: <dir>/a-social.so");
    std::fs::remove_file(dir.path().join("a-social.so")).expect("the file");
    refused(&text, "couldn't calculate checksum for: <dir>/a-social.so");
}

#[test]
fn a_build_that_allows_invalid_signatures_still_reports_them() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    take();
    for allowed in [false, true] {
        let valid = validate_signature_file(&dir.name("none.sig"), allowed);
        assert_eq!((valid, take().len()), (allowed, 1));
    }
}

/// `files` that is an object holds its entries as members. One that is a scalar is an entry
/// itself, which has no members: the library's error for that ends the game.
#[test]
fn an_entry_that_is_no_object_ends_the_game() {
    isolate_test!(
        isolate_test_terminates,
        "[json.exception.type_error.305] cannot use operator[] with a string argument with number"
    );
    let dir = TestDir::new();
    let entry = r#"{"filename": "a", "checksum": "b"}"#;
    let object = format!(r#"{{"signature": "1$", "files": {{"x": {entry}}}}}"#);
    let line = "invalid checksum format: <dir>/a-social.so.sig".to_owned();
    assert_eq!(validate(&dir, &object), (false, vec![line]));
    validate(&dir, r#"{"signature": "1$", "files": 5}"#);
}

#[test]
fn a_signature_that_is_no_string_ends_the_game() {
    isolate_test!(
        isolate_test_terminates,
        "[json.exception.type_error.302] type must be string, but is boolean"
    );
    validate(&TestDir::new(), r#"{"signature": true, "files": []}"#);
}
