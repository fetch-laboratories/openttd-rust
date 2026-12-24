/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of positions and reads across the buffer, and of a file inside a tar.

use super::*;
use crate::fileio_func::fixture::{TestSearchPaths, tar_entry};
use crate::test_kit::TestDir;

/// The low byte of each position, so that a read names where it came from.
fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|i| i.to_le_bytes()[0]).collect()
}

fn open(filename: &[u8]) -> RandomAccessFile {
    RandomAccessFile::new(filename, Subdirectory::NEWGRF_DIR).expect("the file")
}

#[test]
fn reads_cross_the_edge_of_the_buffer() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("newgrf/a.grf", &pattern(1300));
    let mut file = open(b"a.grf");
    assert_eq!((file.start_pos, file.end_pos, file.get_pos()), (0, 1300, 0));

    // A double word with its last two bytes in the next buffer.
    file.skip_bytes(510);
    assert_eq!(file.get_pos(), 510);
    assert_eq!(file.read_byte(), 0xFE);
    file.seek_to(0, SEEK_SET);
    assert_eq!(file.read_byte(), 0);
    file.skip_bytes(509);
    assert_eq!(file.get_pos(), 510);
    assert_eq!(file.read_dword(), 0x0100_FFFE);
    assert_eq!(file.get_pos(), 514);
    assert_eq!(file.read_word(), 0x0302);

    // A block that takes the rest of the buffer and more of the file.
    file.skip_bytes(500);
    let mut block = [0; 100];
    file.read_block(&mut block);
    assert_eq!(block[..], pattern(1300)[1016..1116]);
    assert_eq!(file.get_pos(), 1116);
    // One within a buffer.
    assert_eq!(file.read_byte(), 0x5C);
    file.read_block(&mut block[..2]);
    assert_eq!(block[..2], [0x5D, 0x5E]);

    file.seek_to(3_usize.wrapping_neg(), SEEK_CUR);
    assert_eq!(file.read_byte(), 0x5C);
}

#[test]
fn reads_past_the_end_give_zeros_and_keep_the_position() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("newgrf/a.grf", b"\xFF\xFF\xFF");
    let mut file = open(b"a.grf");
    assert_eq!(file.read_word(), 0xFFFF);
    assert!(!file.at_end_of_file());
    assert_eq!(file.read_dword(), 0xFF);
    assert_eq!(file.get_pos(), 3);
    assert!(file.at_end_of_file());
    let mut block = [7; 2];
    file.read_block(&mut block);
    assert_eq!((block, file.get_pos()), ([7, 7], 3));
}

#[test]
#[expect(unsafe_code, reason = "calls the export over live bytes")]
fn a_file_in_a_tar_starts_at_its_member_and_reads_on_after_it() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let tar = [
        tar_entry("a", b'0', b"x"),
        tar_entry("D/File.v1.GRF", b'0', b"grf"),
    ];
    let tar = dir.write("t.tar", &tar.concat());
    // SAFETY: The name is live for the call.
    unsafe {
        crate::fileio_func::tar::openttd_rust_tar_scanner_add_file(
            Subdirectory::NEWGRF_DIR,
            ByteSpan::of(&tar),
        );
    }
    let separator = std::path::MAIN_SEPARATOR;
    let name = format!("t.tar{separator}D{separator}File.v1.GRF");
    let mut file = open(name.as_bytes());
    assert_eq!(
        (file.start_pos, file.end_pos, file.get_pos()),
        (1536, 1539, 1536)
    );
    assert_eq!(file.filename.as_slice(), name.as_bytes());
    assert_eq!(file.simplified_filename.as_slice(), b"file.v1");
    assert_eq!(file.read_dword(), u32::from_le_bytes(*b"grf\0"));
    assert!(file.at_end_of_file());
}

#[test]
fn a_missing_file_does_not_open() {
    let _paths = TestSearchPaths::new(&[]);
    let status = RandomAccessFile::new(b"missing", Subdirectory::NEWGRF_DIR);
    assert_eq!(status.map(|_| ()), Err(OpenStatus::CANNOT_OPEN));
}
