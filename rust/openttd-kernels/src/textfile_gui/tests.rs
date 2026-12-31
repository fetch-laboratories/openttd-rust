/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */

use super::*;
use crate::lzma::{self, Encoder};
use crate::zlib::{self, DEFAULT_COMPRESSION, Deflate};

/// More than one block of the output.
fn text(first: u8) -> Vec<u8> {
    (0..20_000_u32)
        .map(|i| first.wrapping_add((i % 23).to_le_bytes()[0]))
        .collect()
}

/// `text` as a gzip file: 16 above the size of the window asks for that header.
fn gzip(text: &[u8]) -> Vec<u8> {
    let mut stream = Deflate::new(DEFAULT_COMPRESSION, zlib::MAX_WBITS + 16)
        .unwrap_or_else(|_| panic!("a stream"));
    let mut output = vec![0; text.len()];
    let step = stream.deflate(text, &mut output, zlib::Flush::FINISH);
    assert_eq!(step.status, zlib::Status::STREAM_END);
    output.truncate(step.written);
    output
}

fn xz(text: &[u8]) -> Vec<u8> {
    let mut stream = Encoder::new(2).unwrap_or_else(|_| panic!("a stream"));
    let mut output = vec![0; text.len()];
    let step = stream.code(text, &mut output, lzma::Action::FINISH);
    assert_eq!(step.status, lzma::Status::STREAM_END);
    output.truncate(step.written);
    output
}

/// The stream without its end, and with a changed byte in its middle.
fn broken(stream: &[u8]) -> [Vec<u8>; 2] {
    let mut damaged = stream.to_vec();
    damaged[stream.len() / 2] ^= 0xFF;
    [stream[..stream.len() - 9].to_vec(), damaged]
}

#[test]
fn gunzip_reads_the_first_member_whole_or_nothing() {
    let (a, b) = (text(b'a'), text(b'A'));
    let packed = gzip(&a);
    assert_eq!(gunzip(&packed), a);
    // `inflate` ends with the first member, and the rest is not looked at.
    assert_eq!(gunzip(&[&*packed, &*gzip(&b)].concat()), a);
    for stream in broken(&packed) {
        assert_eq!(gunzip(&stream), b"");
    }
}

#[test]
fn xunzip_reads_all_streams_or_nothing() {
    let (a, b) = (text(b'a'), text(b'A'));
    let packed = xz(&a);
    assert_eq!(xunzip(&packed), a);
    assert_eq!(xunzip(&[&*packed, &*xz(&b)].concat()), [a, b].concat());
    for stream in broken(&packed) {
        assert_eq!(xunzip(&stream), b"");
    }
}
