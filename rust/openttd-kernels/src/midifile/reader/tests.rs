/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Damaged songs of the DOS game, on which the original reads foreign memory. `sound-playback`
//! compares every other song with the original's.

use super::*;

/// A part of a song: the distance to the next one, two bytes that nobody reads, and the data.
fn part(data: &[u8]) -> Vec<u8> {
    let distance = u16::try_from(data.len() + 4).unwrap();
    [&distance.to_le_bytes()[..], &[0, 0], data].concat()
}

/// A song of one segment, and of one track for `channel`.
fn song(channel: u8, track: &[u8]) -> Vec<u8> {
    let segment = part(&[0, 0xFD]);
    [&[100, 1][..], &segment, &[1, channel], &part(track)].concat()
}

/// The data of the song's blocks, or `None` where the song is refused.
fn load(data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut midifile = MidiFile::default();
    midifile.load_mps_data(data)?;
    let blocks = midifile.blocks.iter();
    Some(blocks.map(|block| block.data.to_vec()).collect())
}

/// What each song starts with: the first program of the percussion.
const START: [u8; 2] = [0xC9, 0];

#[test]
fn a_song_that_leaves_its_data_is_refused() {
    let whole = song(0, &[0, 0xC0, 1, 0, 0x90, 60, 64, 3, 0xFF]);
    assert_eq!(
        load(&whole),
        Some(vec![[&START[..], &[0xC0, 1, 0x90, 60, 50]].concat()])
    );
    // The end command is the last byte, so no shorter song has one.
    for length in 0..whole.len() {
        assert_eq!(load(&whole[..length]), None, "{length} bytes");
    }
    // A segment that is not there, and a channel that MIDI lacks.
    assert_eq!(load(&song(0, &[0, 0xFE, 1, 0, 0xFF])), None);
    assert_eq!(load(&song(16, &[0, 0xFF])), None);
    // A list of segments that leads out of the data.
    assert_eq!(load(&[100, 2, 0xFF, 0xFF, 0, 0, 0]), None);
}

/// The applause ends the song, so that the delay after it may be missing.
#[test]
fn a_song_may_end_without_a_delay() {
    let applause = song(0, &[0, 0xC0, 1, 0, 0xC0, 0x7E]);
    assert_eq!(
        load(&applause),
        Some(vec![[&START[..], &[0xC0, 1]].concat()])
    );
}

/// A note before the first program, or after one that the table lacks, is as loud as most.
#[test]
fn a_note_without_a_known_program_has_the_usual_velocity() {
    let track = [0, 0x90, 60, 64, 0, 0xC0, 0x80, 0, 0x90, 61, 64, 0, 0xFF];
    let blocks = [&START[..], &[0x90, 60, 50, 0xC0, 0x80, 0x90, 61, 50]].concat();
    assert_eq!(load(&song(0, &track)), Some(vec![blocks]));
}

/// The bytes that a file gets, up to where the writer gives up.
#[test]
fn a_file_without_an_end_of_its_tempos_or_commands_is_not_written_whole() {
    let dir = crate::test_kit::TestDir::new();
    let name = dir.path().join("song.mid");
    let write = |data: &[u8], ticks: &[u32]| {
        let mut block = DataBlock::at(5);
        block.append(data);
        let tempos = ticks
            .iter()
            .map(|&ticktime| TempoChange { ticktime, tempo: 7 });
        let midifile = MidiFile {
            blocks: NativeVec::from_vec(vec![block]),
            tempos: NativeVec::from_vec(tempos.collect()),
            tickdiv: 96,
        };
        let mut file = FileHandle::open(name.to_str().unwrap().as_bytes(), b"wb").unwrap();
        let written = midifile.write_smf_to(&mut file).is_some();
        assert!(file.close());
        (written, std::fs::read(&name).unwrap().split_off(22))
    };
    let tempo = [0, 0xFF, 0x51, 3, 0, 0, 7];
    let whole = [&tempo[..], &[5, 0x90, 1, 2, 0, 0xFF, 0x2F, 0]].concat();
    assert_eq!(write(&[0x90, 1, 2], &[0, u32::MAX]), (true, whole));
    assert_eq!(write(&[0x90, 1, 2], &[0]), (false, tempo.to_vec()));
    assert_eq!(write(&[0x90, 1, 2], &[]), (false, Vec::new()));
    // Escapes hold any bytes, half a message and a system exclusive one without its end included.
    let started = [&tempo[..], &[5]].concat();
    assert_eq!(write(&[0x90, 1], &[0, u32::MAX]), (false, started.clone()));
    let sysex = [started.as_slice(), &[0xF0]].concat();
    assert_eq!(write(&[0xF0, 1], &[0, u32::MAX]), (false, sysex));
}
