/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! MIDI reader/writer oracle tests (`midi-file-oracle.txt`), damaged DOS songs, `dumpsmf` command,
//! console-registry startup/lazy registration, and `MidiFile` publication lifecycle.

use super::*;
use crate::console::{self, Services as ConsoleServices};
use crate::fileio_func::fixture::TestSearchPaths;
use crate::industrytype::NativeVec;
use crate::news_func::testing::{Effect, take as take_effects};
use crate::oracle;
use crate::test_kit::{TestDir, leak};

const ORACLE: &str = include_str!("midi-file-oracle.txt");

/* ---------- FNV-1a hashing matching midi_file.patch ---------- */

fn fnv_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    h
}

fn hash_midifile(data: &MidiFileData) -> (u64, u64) {
    let mut th = 0xCBF2_9CE4_8422_2325_u64;
    for t in &data.tempos {
        th = fnv_bytes(th, &t.ticktime.to_le_bytes());
        th = fnv_bytes(th, &t.tempo.to_le_bytes());
    }
    let mut bh = 0xCBF2_9CE4_8422_2325_u64;
    for b in &data.blocks {
        bh = fnv_bytes(bh, &b.ticktime.to_le_bytes());
        bh = fnv_bytes(bh, &b.realtime.to_le_bytes());
        bh = fnv_bytes(bh, &(u32::try_from(b.data.len()).unwrap()).to_le_bytes());
        bh = fnv_bytes(bh, &b.data);
    }
    (th, bh)
}

/* ---------- Song builders matching tools/simulation/midi.py ---------- */

const END: &[u8] = b"\xff\x2f\x00";
const MEBIBYTE: usize = 1 << 20;

fn varlen(mut value: u32) -> Vec<u8> {
    let mut encoded = vec![u8::try_from(value & 0x7F).unwrap()];
    value >>= 7;
    while value != 0 {
        encoded.insert(0, u8::try_from((value & 0x7F) | 0x80).unwrap());
        value >>= 7;
    }
    encoded
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, kind];
    out.extend(varlen(u32::try_from(data.len()).unwrap()));
    out.extend_from_slice(data);
    out
}

fn tempo_ev(microseconds: u32) -> Vec<u8> {
    let bytes = microseconds.to_be_bytes();
    meta(0x51, &bytes[1..4])
}

fn sysex_ev(data: &[u8], status: u8) -> Vec<u8> {
    let mut out = vec![status];
    out.extend(varlen(u32::try_from(data.len()).unwrap()));
    out.extend_from_slice(data);
    out
}

fn note(pitch: u8, channel: u8) -> Vec<u8> {
    vec![0x90 | channel, pitch, 64]
}

fn events(timed: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (delta, ev) in timed {
        out.extend(varlen(*delta));
        out.extend_from_slice(ev);
    }
    out
}

fn chunk_with(data: &[u8], tag: [u8; 4], length: Option<u32>) -> Vec<u8> {
    let size = length.unwrap_or_else(|| u32::try_from(data.len()).unwrap());
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(&tag);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn track(timed: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut all = timed.to_vec();
    all.push((0, END.to_vec()));
    chunk_with(&events(&all), *b"MTrk", None)
}

fn smf(tracks: &[Vec<u8>], kind: u16, division: u16, count: Option<u16>) -> Vec<u8> {
    let number = count.unwrap_or_else(|| u16::try_from(tracks.len()).unwrap());
    let mut header = Vec::with_capacity(6);
    header.extend_from_slice(&kind.to_be_bytes());
    header.extend_from_slice(&number.to_be_bytes());
    header.extend_from_slice(&division.to_be_bytes());
    let mut out = chunk_with(&header, *b"MThd", None);
    for t in tracks {
        out.extend_from_slice(t);
    }
    out
}

fn text_track(size: usize) -> Vec<u8> {
    let frame = events(&[
        (0, note(1, 0)),
        (0, meta(1, &vec![0; MEBIBYTE / 2])),
        (0, END.to_vec()),
    ])
    .len();
    let text = vec![0_u8; size - frame + MEBIBYTE / 2];
    track(&[(0, note(1, 0)), (0, meta(1, &text))])
}

fn equal_ticks() -> Vec<u8> {
    let mut tracks = Vec::new();
    for part in 0..5_u8 {
        let mut evs = Vec::new();
        for step in 0..14_u8 {
            evs.push((10, note(step, part)));
            if step % 3 == 0 {
                evs.push((
                    0,
                    tempo_ev(400_001 + 1000 * u32::from(step) + u32::from(part)),
                ));
            }
        }
        tracks.push(track(&evs));
    }
    smf(&tracks, 1, 96, None)
}

fn part(data: &[u8]) -> Vec<u8> {
    let distance = u16::try_from(data.len() + 4).unwrap();
    [&distance.to_le_bytes()[..], &[0, 0], data].concat()
}

fn dos_song(speed: u8, segments: &[Vec<u8>], tracks: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![speed, u8::try_from(segments.len()).unwrap()];
    for seg in segments {
        out.extend(part(seg));
    }
    out.push(u8::try_from(tracks.len()).unwrap());
    for (ch, data) in tracks {
        out.push(*ch);
        out.extend(part(data));
    }
    out
}

fn dos_track(timed: &[(&[u8], u32)], start: u32) -> Vec<u8> {
    let mut out = varlen(start);
    for (ev, delay) in timed {
        out.extend_from_slice(ev);
        out.extend(varlen(*delay));
    }
    out
}

fn build_dos_song() -> Vec<u8> {
    let mut seg0 = dos_track(&[(b"\x90\x3c\x40", 5), (b"\x3e\x40", 0)], 0);
    seg0.push(0xFD);
    let mut seg1 = dos_track(&[(b"\x90\x40\x7f", 9)], 2);
    seg1.push(0xFD);
    dos_song(
        100,
        &[seg0, seg1],
        &[
            (
                0,
                dos_track(
                    &[
                        (b"\xc0\x1e", 0),
                        (b"\x90\x30\x40", 3),
                        (b"\xfe\x01", 4),
                        (b"\xfe\x00", 0),
                        (b"\xc0\x57", 1),
                        (b"\xfe\x00", 200),
                        (b"\x90\x50\x40", 1),
                    ],
                    0,
                ),
            ),
            (
                3,
                dos_track(
                    &[
                        (b"\xc3\x3f", 0),
                        (b"\x93\x31\x40", 6),
                        (b"\x31\x00", 2),
                        (b"\xb3\x00\x5a", 0),
                        (b"\x00\x00", 0),
                        (b"\x5b\x7f", 0),
                        (b"\x7e\x01", 0),
                        (b"\x07\x64", 3),
                        (b"\xe3\x12\x34", 1),
                        (b"\x83\x33\x40", 90),
                        (b"\xff", 0),
                    ],
                    0,
                ),
            ),
            (
                9,
                dos_track(&[(b"\x99\x24\x7f", 12), (b"\x26\x40", 100)], 1),
            ),
        ],
    )
}

fn build_endless_song() -> Vec<u8> {
    let mut evs: Vec<(&[u8], u32)> = vec![
        (b"\xc4\x05", 0),
        (b"\x94\x20\x40", 10_000),
        (b"\x21\x40", 10_000),
        (b"\xb4\x00\xff", 0),
    ];
    let notes: Vec<[u8; 3]> = (0x22..0x2C).map(|p| [0x94, p, 64]).collect();
    for n in &notes {
        evs.push((n.as_slice(), 10_000));
    }
    evs.push((b"\xff", 0));
    dos_song(255, &[], &[(4, dos_track(&evs, 0))])
}

fn build_applauded_song() -> Vec<u8> {
    dos_song(
        255,
        &[],
        &[
            (
                2,
                dos_track(
                    &[(b"\xc2\x12", 0), (b"\x92\x11\x40", 7), (b"\xc0\x7e", 1)],
                    0,
                ),
            ),
            (
                5,
                dos_track(
                    &[
                        (b"\xc5\x05", 0),
                        (b"\x95\x12\x7f", 7),
                        (b"\x13\x7f", 1),
                        (b"\x14\x7f", 1),
                    ],
                    0,
                ),
            ),
        ],
    )
}

fn loaded_midi_py_songs_a() -> Vec<(&'static str, Vec<u8>, bool)> {
    vec![
        (
            "every message and running status",
            smf(
                &[track(&[
                    (0, meta(3, b"a name")),
                    (0, b"\xc1\x20".to_vec()),
                    (0, note(60, 1)),
                    (30, b"\x40\x41".to_vec()),
                    (1, meta(1, b"text")),
                    (0, b"\x43\x00".to_vec()),
                    (0, sysex_ev(b"\x7e\x7f\x09\x01\xf7", 0xF0)),
                    (0, b"\x45\x46".to_vec()),
                    (127, b"\x81\x3c\x10".to_vec()),
                    (128, b"\xa1\x3c\x11".to_vec()),
                    (16_383, b"\xb1\x07\x64".to_vec()),
                    (16_384, b"\xe1\x01\x40".to_vec()),
                    (0, b"\xd1\x22".to_vec()),
                    (5, b"\x23".to_vec()),
                    (2_097_152, b"\xc2\x05".to_vec()),
                    (0, meta(0x7F, b"")),
                ])],
                0,
                96,
                None,
            ),
            false,
        ),
        ("equal ticks", equal_ticks(), false),
        (
            "tempos on and between blocks",
            smf(
                &[
                    track(&[
                        (0, tempo_ev(500_003)),
                        (100, tempo_ev(300_007)),
                        (150, tempo_ev(700_001)),
                    ]),
                    track(&[
                        (50, note(1, 0)),
                        (50, note(2, 0)),
                        (77, note(3, 0)),
                        (200, note(4, 0)),
                        (400, note(5, 0)),
                    ]),
                    track(&[
                        (250, tempo_ev(700_009)),
                        (50, tempo_ev(900_001)),
                        (900, tempo_ev(1)),
                    ]),
                ],
                1,
                97,
                None,
            ),
            false,
        ),
        (
            "no tempo",
            smf(
                &[track(&[(7, note(1, 0)), (1000, note(2, 0))])],
                0,
                0x7FFF,
                None,
            ),
            false,
        ),
        (
            "no tempo at the start",
            smf(
                &[track(&[(9, note(1, 0)), (9, tempo_ev(7)), (9, note(2, 0))])],
                0,
                96,
                None,
            ),
            false,
        ),
    ]
}

fn loaded_midi_py_songs_b(one_note: &[u8]) -> Vec<(&'static str, Vec<u8>, bool)> {
    let mut long_sysex: Vec<u8> = (0..100_u8).chain(0..100_u8).collect();
    long_sysex.push(0xF7);
    vec![
        (
            "system exclusive and escapes",
            smf(
                &[track(&[
                    (0, sysex_ev(b"\x43\x12\x00", 0xF0)),
                    (10, sysex_ev(b"\x43\x12\x01", 0xF7)),
                    (10, sysex_ev(b"\x43\x12\x02\xf7", 0xF7)),
                    (10, sysex_ev(b"\x93\x3c\x40\xc3\x01", 0xF7)),
                    (0, sysex_ev(b"", 0xF7)),
                    (10, sysex_ev(b"", 0xF0)),
                    (10, sysex_ev(&long_sysex, 0xF0)),
                ])],
                0,
                96,
                None,
            ),
            false,
        ),
        (
            "an escape that no file can hold",
            smf(
                &[track(&[
                    (0, note(1, 0)),
                    (5, sysex_ev(b"\xf3\x01", 0xF7)),
                    (5, note(2, 0)),
                ])],
                0,
                96,
                None,
            ),
            false,
        ),
        (
            "deltas beyond the standard",
            smf(
                &[track(&[
                    (0x0FFF_FFFF, note(1, 0)),
                    (0x1FFF_FFFF, note(2, 0)),
                    (0xE000_0000, note(3, 0)),
                ])],
                0,
                96,
                None,
            ),
            false,
        ),
        ("no tracks", smf(&[], 0, 96, None), false),
        (
            "a track without events",
            smf(&[track(&[])], 1, 96, None),
            false,
        ),
        (
            "more data than tracks",
            smf(
                &[one_note.to_vec(), b"MTrk and more".to_vec()],
                0,
                96,
                Some(1),
            ),
            false,
        ),
        (
            "a chunk of 1 MiB",
            smf(&[text_track(MEBIBYTE)], 0, 96, None),
            false,
        ),
    ]
}

fn refused_midi_py_songs_a(one_note: &Vec<u8>) -> Vec<(&'static str, Vec<u8>)> {
    let mut short_hdr = smf(&[], 0, 96, None);
    short_hdr.pop();
    let mut another_hdr = smf(std::slice::from_ref(one_note), 0, 96, None);
    another_hdr[..4].copy_from_slice(b"MThe");
    let mut hdr7 = smf(std::slice::from_ref(one_note), 0, 96, None);
    let pos6 = hdr7.iter().position(|&b| b == 6).unwrap();
    hdr7[pos6] = 7;

    vec![
        ("a short header", short_hdr),
        ("another header", another_hdr),
        ("a header of 7 bytes", hdr7),
        ("format 2", smf(std::slice::from_ref(one_note), 2, 96, None)),
        (
            "SMPTE time",
            smf(std::slice::from_ref(one_note), 0, 0xE728, None),
        ),
        ("no ticks", smf(std::slice::from_ref(one_note), 0, 0, None)),
        (
            "fewer tracks than the header says",
            smf(std::slice::from_ref(one_note), 0, 96, Some(2)),
        ),
        (
            "another chunk",
            smf(
                &[
                    one_note.clone(),
                    chunk_with(&events(&[(0, END.to_vec())]), *b"MTrl", None),
                ],
                1,
                96,
                None,
            ),
        ),
        (
            "an empty chunk",
            smf(&[chunk_with(b"", *b"MTrk", None)], 0, 96, None),
        ),
        (
            "a truncated track",
            smf(
                &[chunk_with(
                    &events(&[(0, note(1, 0)), (0, END.to_vec())]),
                    *b"MTrk",
                    Some(99),
                )],
                0,
                96,
                None,
            ),
        ),
        (
            "a chunk above 1 MiB",
            smf(&[text_track(MEBIBYTE + 1)], 0, 96, None),
        ),
        (
            "a tempo of two bytes",
            smf(
                &[track(&[(0, note(1, 0)), (0, meta(0x51, b"\x07\xa1"))])],
                0,
                96,
                None,
            ),
        ),
        (
            "an end with data",
            smf(
                &[chunk_with(
                    &events(&[(0, note(1, 0)), (0, meta(0x2F, b"\0"))]),
                    *b"MTrk",
                    None,
                )],
                0,
                96,
                None,
            ),
        ),
    ]
}

fn refused_midi_py_songs_b() -> Vec<(&'static str, Vec<u8>)> {
    let mut delta_no_ev = events(&[(0, note(1, 0))]);
    delta_no_ev.push(5);
    let mut half_delta = events(&[(0, note(1, 0))]);
    half_delta.push(0x81);
    let trk = |bytes: Vec<u8>| smf(&[chunk_with(&bytes, *b"MTrk", None)], 0, 96, None);

    vec![
        (
            "a real-time message",
            smf(
                &[track(&[(0, note(1, 0)), (0, b"\xf8".to_vec())])],
                0,
                96,
                None,
            ),
        ),
        ("a delta without an event", trk(delta_no_ev)),
        (
            "a program without its number",
            trk(events(&[(0, note(1, 0)), (0, b"\xc0".to_vec())])),
        ),
        (
            "a meta event without its kind",
            trk(events(&[(0, note(1, 0)), (0, b"\xff".to_vec())])),
        ),
        (
            "a meta event without its length",
            trk(events(&[(0, note(1, 0)), (0, b"\xff\x01".to_vec())])),
        ),
        (
            "half a tempo",
            trk(events(&[
                (0, note(1, 0)),
                (0, b"\xff\x51\x03\x07".to_vec()),
            ])),
        ),
        (
            "a system exclusive message without its length",
            trk(events(&[(0, note(1, 0)), (0, b"\xf0".to_vec())])),
        ),
        (
            "half a system exclusive message",
            trk(events(&[
                (0, note(1, 0)),
                (0, b"\xf0\x05\x43\x12".to_vec()),
            ])),
        ),
        (
            "an escape without its length",
            trk(events(&[(0, note(1, 0)), (0, b"\xf7".to_vec())])),
        ),
        (
            "half an escape",
            trk(events(&[
                (0, note(1, 0)),
                (0, b"\xf7\x05\x90\x01".to_vec()),
            ])),
        ),
        (
            "half a message",
            trk(events(&[(0, note(1, 0)), (0, b"\x90\x01".to_vec())])),
        ),
        ("half a delta", trk(half_delta)),
        (
            "an empty text at the end",
            trk(events(&[(0, meta(1, b""))])),
        ),
        (
            "a text past the end",
            trk(events(&[(0, note(1, 0)), (0, b"\xff\x01\x05ab".to_vec())])),
        ),
    ]
}

fn all_midi_py_songs() -> Vec<(&'static str, Vec<u8>, bool)> {
    let one_note = track(&[(3, note(60, 0))]);
    let mut songs = loaded_midi_py_songs_a();
    songs.extend(loaded_midi_py_songs_b(&one_note));
    for (name, data) in refused_midi_py_songs_a(&one_note)
        .into_iter()
        .chain(refused_midi_py_songs_b())
    {
        songs.push((name, data, false));
    }
    songs.push(("a DOS song", build_dos_song(), true));
    songs.push(("an endless DOS song", build_endless_song(), true));
    assert_eq!(songs.len(), 41);
    songs
}

/// All 41 songs of `tools/simulation/midi.py` (including partial SMF output on `writes=False`) and
/// double-`LoadMpsData` append (Steering 50 Audit F1) match pinned `src/music/midifile.cpp`.
#[test]
fn midi_file_matches_original_oracle() {
    let sections = oracle::parse(ORACLE);
    let dir = TestDir::new();
    let dirs = vec![&dir; crate::fileio_type::Searchpath::all().count()];
    let _paths = TestSearchPaths::new(&dirs);
    let out_path = dir.path().join("out.mid");
    let out_bytes = out_path.to_str().unwrap().as_bytes();
    let songs = all_midi_py_songs();

    let mut actual_songs = Vec::with_capacity(songs.len());
    for (name, data, is_dos) in &songs {
        let in_hash = fnv_bytes(0xCBF2_9CE4_8422_2325, data);
        let mut mf = MidiFile::new();
        let loaded = if *is_dos {
            mf.load_mps_data(data)
        } else {
            dir.write("baseset/in.mid", data);
            mf.load_file(b"in.mid")
        };
        let (th, bh) = hash_midifile(mf.data());
        let (written, out_len, out_hash) = if loaded {
            let w = mf.data().write_smf(out_bytes);
            let bytes = std::fs::read(&out_path).unwrap();
            (
                u8::from(w),
                bytes.len(),
                fnv_bytes(0xCBF2_9CE4_8422_2325, &bytes),
            )
        } else {
            (0, 0, 0)
        };
        actual_songs.push((
            (*name).to_owned(),
            format!(
                "{} {:016x} {} {} {} {:016x} {} {:016x} {} {} {:016x}",
                data.len(),
                in_hash,
                u8::from(loaded),
                mf.data().tickdiv,
                mf.data().tempos.len(),
                th,
                mf.data().blocks.len(),
                bh,
                written,
                out_len,
                out_hash,
            ),
        ));
    }
    assert_eq!(oracle::check(&sections, "song", actual_songs), 41);

    // Double LoadMpsData append (Audit F1) + LoadFile clear.
    let mut mf = MidiFile::new();
    let ok1 = mf.load_mps_data(&songs[39].1);
    let ok2 = mf.load_mps_data(&build_applauded_song());
    let (th1, bh1) = hash_midifile(mf.data());
    let row1 = format!(
        "{} {} {} {} {:016x} {} {:016x}",
        u8::from(ok1),
        u8::from(ok2),
        mf.data().tickdiv,
        mf.data().tempos.len(),
        th1,
        mf.data().blocks.len(),
        bh1,
    );
    dir.write("baseset/clear.mid", &songs[0].1);
    let ok3 = mf.load_file(b"clear.mid");
    let (th2, bh2) = hash_midifile(mf.data());
    let row2 = format!(
        "{} 1 {} {} {:016x} {} {:016x}",
        u8::from(ok3),
        mf.data().tickdiv,
        mf.data().tempos.len(),
        th2,
        mf.data().blocks.len(),
        bh2,
    );
    assert_eq!(
        oracle::check(
            &sections,
            "append",
            [
                ("double LoadMpsData".to_owned(), row1),
                ("LoadFile clears".to_owned(), row2),
            ],
        ),
        2
    );
}

/* ---------- Damaged DOS songs (where original reads foreign memory) ---------- */

/// A song of one segment, and of one track for `channel`.
fn song(channel: u8, track_data: &[u8]) -> Vec<u8> {
    let segment = part(&[0, 0xFD]);
    [&[100, 1][..], &segment, &[1, channel], &part(track_data)].concat()
}

/// The data of the song's blocks, or `None` where the song is refused.
fn load(data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut midifile = MidiFileData::default();
    midifile.load_mps_data(data)?;
    Some(
        midifile
            .blocks
            .iter()
            .map(|block| block.data.clone())
            .collect(),
    )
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
    // Another channel of the same tick must still be whole.
    let channel = |data: &[u8]| {
        let applause = part(&[0, 0xC0, 0x7E, 1]);
        load(&[&[100, 0, 2, 0][..], &applause, &[1], &part(data)].concat())
    };
    assert!(channel(&[0, 0xFF]).is_some());
    assert_eq!(channel(&[0, 0xFE, 0]), None);
    assert_eq!(channel(&[0, 0x91, 60]), None);
}

/// A note before the first program, or after one that the table lacks, is as loud as most.
#[test]
fn a_note_without_a_known_program_has_the_usual_velocity() {
    let track_data = [0, 0x90, 60, 64, 0, 0xC0, 0x80, 0, 0x90, 61, 64, 0, 0xFF];
    let blocks = [&START[..], &[0x90, 60, 50, 0xC0, 0x80, 0x90, 61, 50]].concat();
    assert_eq!(load(&song(0, &track_data)), Some(vec![blocks]));
}

/// The bytes that a file gets, up to where the writer gives up.
#[test]
fn a_file_without_an_end_of_its_tempos_or_commands_is_not_written_whole() {
    let dir = TestDir::new();
    let name = dir.path().join("song.mid");
    let write = |data: &[u8], ticks: &[u32]| {
        let mut block = DataBlock::at(5);
        block.append(data);
        let tempos = ticks
            .iter()
            .map(|&ticktime| TempoChange { ticktime, tempo: 7 })
            .collect();
        let midifile = MidiFileData {
            blocks: vec![block],
            tempos,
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

/* ---------- Publication, concurrent move_from/load failure, and dumpsmf ---------- */

fn is_published(file: &MidiFile) -> bool {
    lock_instance()
        .as_ref()
        .is_some_and(|(id, _)| *id == file.id)
}

/// A song that its CAT file lacks leaves the current one to `dumpsmf`; and if `move_from`
/// publishes `current_file` while a temporary `new_song` is loading and then fails/drops,
/// `current_file` stays published without being overwritten or cleared.
#[test]
fn publication_survives_missing_cat_and_superseded_failed_load() {
    let dir = TestDir::new();
    let dirs = vec![&dir; crate::fileio_type::Searchpath::all().count()];
    let _paths = TestSearchPaths::new(&dirs);
    let whole = song(0, &[0, 0xFF]);
    let entry = [&[0][..], &whole].concat();
    let sizes = [8, u32::try_from(whole.len()).unwrap()].map(u32::to_le_bytes);
    dir.write("baseset/dos.cat", &[sizes.concat(), entry].concat());
    let mut info = MusicSongInfo::new();
    info.filetype = MusicTrackType::MTT_MPSMIDI;
    info.filename = NativeVec::from_vec(b"dos.cat".to_vec());

    let mut current = MidiFile::new();
    assert!(!is_published(&current));
    assert!(current.load_song(&info));
    assert!(is_published(&current));

    // Missing CAT entry leaves published song untouched.
    info.cat_index = 1;
    assert!(!MidiFile::new().load_song(&info));
    assert!(is_published(&current));
    assert!(!current.load_song(&info));
    assert!(is_published(&current));
    assert_eq!(current.data().blocks.len(), 1);

    // Simulate WinMM timer step 4 publishing `active` while `temp` is mid-`load_file`:
    // `temp` publishes at entry, `active.move_from` supersedes it, then `temp`'s failing load
    // completes and drops without overwriting or clearing `active`'s published snapshot.
    let mut active = MidiFile::new();
    let mut temp = MidiFile::new();
    let temp_id = temp.id;
    assert!(!temp.load_file_with(b"no-such-file.mid", || {
        assert!(
            lock_instance()
                .as_ref()
                .is_some_and(|(id, _)| *id == temp_id)
        );
        active.move_from(&mut current);
        assert!(is_published(&active));
    }));
    assert!(is_published(&active));
    drop(temp);
    assert!(is_published(&active));
    assert_eq!(
        lock_instance().as_ref().unwrap().1.blocks.len(),
        1,
        "published snapshot still holds active's song"
    );

    drop(active);
    assert!(lock_instance().is_none());
}

fn console_texts() -> Vec<(u16, String)> {
    take_effects()
        .into_iter()
        .filter_map(|e| match e {
            Effect::IConsolePrint(colour, text) => {
                Some((colour, String::from_utf8_lossy(&text).into_owned()))
            }
            _ => None,
        })
        .collect()
}

fn assert_dumpsmf_arg_errors(dumpsmf: fn(&[&[u8]]) -> bool) {
    take_effects();
    assert!(dumpsmf(&[]));
    assert_eq!(
        console_texts(),
        [(
            CC_HELP.to_underlying(),
            "Write the current song to a Standard MIDI File. Usage: 'dumpsmf <filename>'."
                .to_owned()
        )]
    );

    assert!(!dumpsmf(&[b"dumpsmf"]));
    assert_eq!(
        console_texts(),
        [(
            CC_WARNING.to_underlying(),
            "You must specify a filename to write MIDI data to.".to_owned()
        )]
    );

    assert!(!dumpsmf(&[b"dumpsmf", b"two", b"names.mid"]));
    assert_eq!(
        console_texts(),
        [(
            CC_WARNING.to_underlying(),
            "You must specify a filename to write MIDI data to.".to_owned()
        )]
    );

    assert!(!dumpsmf(&[b"dumpsmf", b"late.mid"]));
    assert_eq!(
        console_texts(),
        [(
            CC_ERROR.to_underlying(),
            "There is no MIDI file loaded currently, make sure music is playing, \
             and you're using a driver that works with raw MIDI."
                .to_owned()
        )]
    );
}

/// `dumpsmf` command arguments (help, missing/extra args, no song, live write, failing write)
/// and console-registry registration (Unix lazy on first conversion vs Windows startup).
#[test]
fn dumpsmf_command_and_console_registration() {
    let dir = TestDir::new();
    let dirs = vec![&dir; crate::fileio_type::Searchpath::all().count()];
    let _paths = TestSearchPaths::new(&dirs);
    std::fs::create_dir_all(dir.path().join("screenshot")).unwrap();
    console::bind(leak(ConsoleServices::TEST_TABLE));

    #[cfg(unix)]
    {
        // Before first conversion on Unix, `dumpsmf` is NOT registered yet.
        assert!(console::cmd_get(b"dumpsmf", |_| ()).is_none());

        let whole = song(0, &[0, 0xFF]);
        let entry = [&[0][..], &whole].concat();
        let sizes = [8, u32::try_from(whole.len()).unwrap()].map(u32::to_le_bytes);
        dir.write("baseset/dos.cat", &[sizes.concat(), entry].concat());
        let mut info = MusicSongInfo::new();
        info.filetype = MusicTrackType::MTT_MPSMIDI;
        info.filename = NativeVec::from_vec(b"dos.cat".to_vec());
        assert!(get_smf_file(&info).is_some());
        assert!(console::cmd_get(b"dumpsmf", |_| ()).is_some());
    }

    #[cfg(windows)]
    {
        // On Windows, `IConsoleStdLibRegister` registers `dumpsmf` at startup.
        crate::console_cmds::iconsole_std_lib_register();
        assert!(console::cmd_get(b"dumpsmf", |_| ()).is_some());
    }

    let Some(IConsoleCmdProc::Rust(dumpsmf)) = console::cmd_get(b"dumpsmf", |cmd| cmd.proc) else {
        panic!("expected Rust dumpsmf command");
    };

    assert_dumpsmf_arg_errors(dumpsmf);

    let sections = oracle::parse(ORACLE);
    let oracle_smf_expect = |case_index: usize| -> (usize, u64) {
        let row = sections["song"].case(case_index).unwrap();
        let cols: Vec<&str> = row.split_whitespace().collect();
        let len = cols[cols.len() - 2].parse::<usize>().unwrap();
        let hash = u64::from_str_radix(cols[cols.len() - 1], 16).unwrap();
        (len, hash)
    };

    // Live DOS song (`load_mps_data`, case 39): dumped SMF bytes must match the pinned original.
    let mut mf = MidiFile::new();
    assert!(mf.load_mps_data(&build_dos_song()));
    assert!(dumpsmf(&[b"dumpsmf", b"dumped_dos.mid"]));
    let msgs = console_texts();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].0, CC_INFO.to_underlying());
    assert!(msgs[0].1.starts_with("Dumping MIDI to '"));
    assert_eq!(
        msgs[1],
        (
            CC_INFO.to_underlying(),
            "File written successfully.".to_owned()
        )
    );
    let dos_dumped = std::fs::read(dir.path().join("screenshot/dumped_dos.mid")).unwrap();
    assert_eq!(
        (
            dos_dumped.len(),
            fnv_bytes(0xCBF2_9CE4_8422_2325, &dos_dumped)
        ),
        oracle_smf_expect(39)
    );

    // Live SMF song (`load_file`, case 0): dumped SMF bytes must match the pinned original.
    let (_, smf_bytes, _) = loaded_midi_py_songs_a().into_iter().next().unwrap();
    dir.write("baseset/live_smf.mid", &smf_bytes);
    assert!(mf.load_file(b"live_smf.mid"));
    assert!(dumpsmf(&[b"dumpsmf", b"dumped_smf.mid"]));
    let msgs = console_texts();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].0, CC_INFO.to_underlying());
    assert_eq!(
        msgs[1],
        (
            CC_INFO.to_underlying(),
            "File written successfully.".to_owned()
        )
    );
    let smf_dumped = std::fs::read(dir.path().join("screenshot/dumped_smf.mid")).unwrap();
    assert_eq!(
        (
            smf_dumped.len(),
            fnv_bytes(0xCBF2_9CE4_8422_2325, &smf_dumped)
        ),
        oracle_smf_expect(0)
    );

    assert!(!dumpsmf(&[b"dumpsmf", b"no_such_dir/fail.mid"]));
    let msgs = console_texts();
    assert_eq!(msgs.len(), 2);
    assert_eq!(
        msgs[1],
        (
            CC_ERROR.to_underlying(),
            "An error occurred writing MIDI file.".to_owned()
        )
    );
}
