/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Oracle comparison tests for `win32_m` playback, `dmusic` DLS parsing/packing, and `dmusic`
//! playback loop against pinned `src/music/win32_m.cpp` and `src/music/dmusic.cpp`
//! (`win32-music-oracle.txt`).

use crate::dmusic::dls::{
    DlsFile, F_INSTRUMENT_DRUMS, instrument_download_size, pack_instrument_download,
    pack_wave_download, wave_download_alloc_size,
};
use crate::dmusic::playback::{DMusicOutput, MS_TO_REFTIME, run_playback_loop};
use crate::midi::PlaybackSegment;
use crate::midifile::{DataBlock, MidiFile, MidiFileData};
use crate::oracle;
use crate::test_kit::TestDir;
use crate::win32_m::playback::{OwnedSysex, Win32MidiCore, Win32MidiOutput};
use std::fmt::Write as _;
use std::mem::MaybeUninit;

const ORACLE: &str = include_str!("win32-music-oracle.txt");

fn fnv(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    h
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn make_midi_file(blocks: Vec<(u32, i64, Vec<u8>)>) -> MidiFile {
    let data = MidiFileData {
        blocks: blocks
            .into_iter()
            .map(|(ticktime, realtime, data)| DataBlock {
                ticktime,
                realtime,
                data,
            })
            .collect(),
        tempos: Vec::new(),
        tickdiv: 0,
    };
    MidiFile::from_data_for_test(data)
}

/* ---------- Part 1: win32_m playback oracle ---------- */

struct MockWin32Out {
    clocks: Vec<u32>,
    clock_idx: usize,
    events: Vec<String>,
}

impl MockWin32Out {
    fn new(clocks: Vec<u32>) -> Self {
        Self {
            clocks,
            clock_idx: 0,
            events: Vec::new(),
        }
    }
}

impl Win32MidiOutput for MockWin32Out {
    fn time_get_time(&mut self) -> u32 {
        if self.clock_idx < self.clocks.len() {
            let v = self.clocks[self.clock_idx];
            self.clock_idx += 1;
            v
        } else {
            *self.clocks.last().unwrap()
        }
    }
    fn reset(&mut self) {
        self.events.push("RESET".to_owned());
    }
    fn short_msg(&mut self, msg: u32) {
        self.events.push(format!("SHORT:{msg:06x}"));
    }
    fn sysex(&mut self, msg: OwnedSysex) {
        self.events.push(format!("SYSEX:{}", hex(msg.as_bytes())));
    }
    fn kill_timer(&mut self, timer_id: u32) {
        self.events.push(format!("KILL:{timer_id}"));
    }
}

fn record_win32(
    actual: &mut Vec<(String, String)>,
    tag: &str,
    core: &Win32MidiCore,
    out: &mut MockWin32Out,
) {
    let mut line = tag.to_owned();
    for e in out.events.drain(..) {
        let _ = write!(line, " {e}");
    }
    let _ = write!(
        line,
        " | p={} ds={} dst={} blk={} pst={} tid={} cv={}",
        u8::from(core.playing),
        core.do_start,
        u8::from(core.do_stop),
        core.current_block,
        core.playback_start_time,
        core.timer_id,
        core.current_volume,
    );
    actual.push((tag.to_owned(), line));
}

fn run_win32_case1(core: &mut Win32MidiCore, actual: &mut Vec<(String, String)>) {
    /* Case 1: 4-step startup with DWORD wrap, all message types, volume throttle, end stop & kill. */
    core.time_period = 5;
    core.timer_id = 42;
    core.playing = false;
    core.do_start = 1;
    core.do_stop = false;
    core.new_volume = 100;
    core.playback_start_time = 0xFFFF_FFE0;
    core.next_file = make_midi_file(vec![
        (
            0,
            0,
            vec![
                0xC0, 0x05, 0xD0, 0x10, 0x90, 0x3C, 0x40, 0x3E, 0x40, 0x80, 0x3C, 0x00, 0xA0, 0x3E,
                0x20, 0xE0, 0x10, 0x20,
            ],
        ),
        (
            10,
            100_000,
            vec![
                0xB0, 0x07, 0x64, 0xB0, 0x0A, 0x40, 0xF0, 0x7E, 0x01, 0xF7, 0xF1, 0x02, 0xF2, 0x03,
                0x04, 0xF3, 0x05, 0xF6,
            ],
        ),
    ]);
    core.next_segment = PlaybackSegment {
        start: 0,
        end: 0,
        start_block: 0,
        r#loop: false,
    };
    let mut out = MockWin32Out::new(vec![
        0x0000_0011,
        0x0000_0012,
        0x0000_0012,
        0x0000_0044,
        0x0000_0044,
        0x0000_0076,
        0x0000_0076,
        0x0000_00A8,
        0x0000_00A8,
        0x0000_00B0,
        0x0000_0110,
        0x0000_0120,
        0x0000_0130,
    ]);
    for tick in 0..8 {
        if tick == 5 {
            core.new_volume = 64;
        }
        core.timer_tick(42, &mut out);
        record_win32(actual, &format!("c1_t{tick}"), core, &mut out);
    }
}

#[test]
fn win32_m_playback_matches_original_oracle() {
    let sections = oracle::parse(ORACLE);
    let mut actual: Vec<(String, String)> = Vec::new();
    let mut core = Win32MidiCore::new();

    run_win32_case1(&mut core, &mut actual);

    /* Case 2: override_start non-looping preload_bytes delay compensation + volume throttle countdown. */
    core.timer_id = 77;
    core.do_start = 4;
    core.do_stop = false;
    core.playing = false;
    core.new_volume = 80;
    core.playback_start_time = 1000;
    core.next_file = make_midi_file(vec![
        (0, 0, vec![0xF6; 21]),
        (50, 200_000, vec![0x91, 0x40, 0x50]),
        (100, 300_000, vec![0x91, 0x42, 0x50]),
    ]);
    core.next_segment = PlaybackSegment {
        start: 50,
        end: 0,
        start_block: 0,
        r#loop: false,
    };
    let mut out = MockWin32Out::new(vec![1050, 1050, 1050, 1060, 1070, 1080, 1090, 1160]);
    for tick in 0..6 {
        if tick == 1 {
            core.new_volume = 40;
        }
        core.timer_tick(77, &mut out);
        record_win32(&mut actual, &format!("c2_t{tick}"), &core, &mut out);
    }

    /* Case 3: override_start + override_end looping, then end-of-blocks looping. */
    core.timer_id = 99;
    core.do_start = 4;
    core.do_stop = false;
    core.playing = false;
    core.new_volume = 127;
    core.playback_start_time = 2000;
    core.next_file = make_midi_file(vec![
        (0, 0, vec![0xC2, 0x01]),
        (50, 50_000, vec![0x92, 0x30, 0x60]),
        (100, 100_000, vec![0x92, 0x32, 0x60]),
    ]);
    core.next_segment = PlaybackSegment {
        start: 50,
        end: 100,
        start_block: 0,
        r#loop: true,
    };
    let mut out = MockWin32Out::new(vec![2050, 2050, 2110, 2115, 2170, 2175]);
    for tick in 0..2 {
        core.timer_tick(99, &mut out);
        record_win32(&mut actual, &format!("c3_t{tick}"), &core, &mut out);
    }
    core.current_segment.end = 0;
    let mut out = MockWin32Out::new(vec![2230, 2235]);
    core.timer_tick(99, &mut out);
    record_win32(&mut actual, "c3_eob", &core, &mut out);

    assert_eq!(oracle::check(&sections, "win32_m", actual), 17);
}

/* ---------- Part 2: DLS parsing and buffer packing oracle ---------- */

fn push_u16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn push_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn chunk(tag: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&tag);
    push_u32(&mut out, u32::try_from(body.len()).unwrap());
    out.extend_from_slice(body);
    out
}

fn list_chunk(list_type: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(4 + body.len());
    inner.extend_from_slice(&list_type);
    inner.extend_from_slice(body);
    chunk(*b"LIST", &inner)
}

fn make_dls_waves_and_pool() -> (Vec<u8>, Vec<u8>) {
    let mut fmt0 = Vec::new();
    push_u16(&mut fmt0, 1);
    push_u16(&mut fmt0, 1);
    push_u32(&mut fmt0, 22050);
    push_u32(&mut fmt0, 44100);
    push_u16(&mut fmt0, 2);
    push_u16(&mut fmt0, 16);
    push_u16(&mut fmt0, 0xABCD);

    let mut wsmp0 = Vec::new();
    push_u32(&mut wsmp0, 24);
    push_u16(&mut wsmp0, 62);
    push_u16(&mut wsmp0, 0xFFFC);
    push_u32(&mut wsmp0, 100);
    push_u32(&mut wsmp0, 1);
    push_u32(&mut wsmp0, 2);
    push_u32(&mut wsmp0, 0);
    for (lt, ls, ll) in [(0, 10, 20), (1, 30, 40)] {
        push_u32(&mut wsmp0, 16);
        push_u32(&mut wsmp0, lt);
        push_u32(&mut wsmp0, ls);
        push_u32(&mut wsmp0, ll);
    }
    let mut w0_body = Vec::new();
    w0_body.extend(chunk(*b"fmt ", &fmt0));
    w0_body.extend(chunk(*b"wsmp", &wsmp0));
    w0_body.extend(chunk(*b"data", &[1, 2, 3, 4, 5, 6]));
    w0_body.extend(chunk(*b"INFO", b"hi"));
    w0_body.extend(chunk(*b"XYZ ", &[9, 9]));
    let w0 = list_chunk(*b"wave", &w0_body);

    let mut fmt1 = Vec::new();
    push_u16(&mut fmt1, 1);
    push_u16(&mut fmt1, 2);
    push_u32(&mut fmt1, 44100);
    push_u32(&mut fmt1, 176_400);
    push_u16(&mut fmt1, 4);
    push_u16(&mut fmt1, 16);
    let mut w1_body = Vec::new();
    w1_body.extend(chunk(*b"fmt ", &fmt1));
    w1_body.extend(chunk(*b"data", &[10, 20, 30, 40]));
    let w1 = list_chunk(*b"wave", &w1_body);

    let mut wvpl_body = Vec::new();
    let off0 = 0_u32;
    wvpl_body.extend(&w0);
    let off1 = u32::try_from(wvpl_body.len()).unwrap();
    wvpl_body.extend(&w1);
    wvpl_body.extend(list_chunk(*b"JUNK", &[1, 2]));
    wvpl_body.extend(chunk(*b"PAD ", &[3, 4]));

    let mut ptbl = Vec::new();
    push_u32(&mut ptbl, 12);
    push_u32(&mut ptbl, 3);
    push_u32(&mut ptbl, 0);
    push_u32(&mut ptbl, off0);
    push_u32(&mut ptbl, off1);
    push_u32(&mut ptbl, 0x9999);
    (wvpl_body, ptbl)
}

fn make_dls_art(count: u32) -> Vec<u8> {
    let mut a = Vec::new();
    push_u32(&mut a, 12);
    push_u32(&mut a, count);
    push_u32(&mut a, 0);
    for i in 0..count {
        let i16v = u16::try_from(i).unwrap();
        push_u16(&mut a, 1 + i16v);
        push_u16(&mut a, 2 + i16v);
        push_u16(&mut a, 3 + i16v);
        push_u16(&mut a, 4 + i16v);
        push_u32(&mut a, 1000 * (i + 1));
    }
    let mut l = Vec::new();
    l.extend(chunk(*b"SKIP", &[7]));
    l.extend(chunk(*b"art1", &a));
    list_chunk(*b"lart", &l)
}

fn make_dls_instruments() -> Vec<u8> {
    let mut r0_body = Vec::new();
    {
        let mut rgnh = Vec::new();
        for x in [0, 60, 0, 127, 1, 2] {
            push_u16(&mut rgnh, x);
        }
        let mut wlnk = Vec::new();
        push_u16(&mut wlnk, 3);
        push_u16(&mut wlnk, 4);
        push_u32(&mut wlnk, 1);
        push_u32(&mut wlnk, 1);
        let mut wsmp = Vec::new();
        push_u32(&mut wsmp, 20);
        push_u16(&mut wsmp, 55);
        push_u16(&mut wsmp, 5);
        push_u32(&mut wsmp, 0);
        push_u32(&mut wsmp, 0);
        push_u32(&mut wsmp, 1);
        push_u32(&mut wsmp, 16);
        push_u32(&mut wsmp, 0);
        push_u32(&mut wsmp, 1);
        push_u32(&mut wsmp, 2);
        r0_body.extend(chunk(*b"rgnh", &rgnh));
        r0_body.extend(chunk(*b"wlnk", &wlnk));
        r0_body.extend(chunk(*b"wsmp", &wsmp));
        r0_body.extend(make_dls_art(1));
        r0_body.extend(chunk(*b"INFO", &[0]));
        r0_body.extend(chunk(*b"UNKR", &[5]));
    }
    let mut r1_body = Vec::new();
    {
        let mut rgnh = Vec::new();
        for x in [61, 127, 10, 120, 0, 0] {
            push_u16(&mut rgnh, x);
        }
        let mut wlnk = Vec::new();
        push_u16(&mut wlnk, 0);
        push_u16(&mut wlnk, 0);
        push_u32(&mut wlnk, 1);
        push_u32(&mut wlnk, 0);
        r1_body.extend(chunk(*b"rgnh", &rgnh));
        r1_body.extend(chunk(*b"wlnk", &wlnk));
    }
    let mut lrgn0 = Vec::new();
    lrgn0.extend(list_chunk(*b"rgn ", &r0_body));
    lrgn0.extend(list_chunk(*b"rgn ", &r1_body));
    lrgn0.extend(list_chunk(*b"BADL", &[1]));
    lrgn0.extend(chunk(*b"BADC", &[2]));
    let mut insh0 = Vec::new();
    push_u32(&mut insh0, 2);
    push_u32(&mut insh0, 0x0000_0305);
    push_u32(&mut insh0, 42);
    let mut ins0_body = Vec::new();
    ins0_body.extend(chunk(*b"insh", &insh0));
    ins0_body.extend(make_dls_art(2));
    ins0_body.extend(list_chunk(*b"lrgn", &lrgn0));
    ins0_body.extend(chunk(*b"INFO", &[1]));
    ins0_body.extend(chunk(*b"UNKI", &[2]));

    let mut r2_body = Vec::new();
    {
        let mut rgnh = Vec::new();
        for x in [36, 36, 0, 127, 0, 0] {
            push_u16(&mut rgnh, x);
        }
        let mut wlnk = Vec::new();
        push_u16(&mut wlnk, 0);
        push_u16(&mut wlnk, 0);
        push_u32(&mut wlnk, 1);
        push_u32(&mut wlnk, 2);
        r2_body.extend(chunk(*b"rgnh", &rgnh));
        r2_body.extend(chunk(*b"wlnk", &wlnk));
    }
    let mut insh1 = Vec::new();
    push_u32(&mut insh1, 1);
    push_u32(&mut insh1, F_INSTRUMENT_DRUMS | 0x0102);
    push_u32(&mut insh1, 7);
    let mut ins1_body = Vec::new();
    ins1_body.extend(chunk(*b"insh", &insh1));
    ins1_body.extend(list_chunk(*b"lrgn", &list_chunk(*b"rgn ", &r2_body)));

    let mut lins_body = Vec::new();
    lins_body.extend(list_chunk(*b"ins ", &ins0_body));
    lins_body.extend(list_chunk(*b"ins ", &ins1_body));
    lins_body.extend(list_chunk(*b"NOPE", &[0]));
    lins_body.extend(chunk(*b"NOP2", &[0]));
    lins_body
}

fn make_dls_sample() -> Vec<u8> {
    let (wvpl_body, ptbl) = make_dls_waves_and_pool();
    let lins_body = make_dls_instruments();
    let mut colh = Vec::new();
    push_u32(&mut colh, 2);
    let mut dls_body = Vec::new();
    dls_body.extend_from_slice(b"DLS ");
    dls_body.extend(chunk(*b"colh", &colh));
    dls_body.extend(list_chunk(*b"lins", &lins_body));
    dls_body.extend(list_chunk(*b"wvpl", &wvpl_body));
    dls_body.extend(chunk(*b"ptbl", &ptbl));
    dls_body.extend(chunk(*b"INFO", b"d"));
    dls_body.extend(chunk(*b"UNKT", b"x"));
    chunk(*b"RIFF", &dls_body)
}

#[test]
#[expect(
    unsafe_code,
    reason = "reads test buffers that this test pre-fills with MaybeUninit::new(0xCC) before packing"
)]
fn dls_parser_and_packer_match_original_oracle() {
    let sections = oracle::parse(ORACLE);
    let dir = TestDir::new();
    let path = dir.path().join("sample.dls");
    let path_bytes = path.to_str().unwrap().as_bytes();
    let data = make_dls_sample();
    std::fs::write(&path, &data).unwrap();

    let mut actual: Vec<(String, String)> = Vec::new();
    for app in [0_u32, 4] {
        let mut dls = DlsFile::default();
        assert!(dls.load_file(path_bytes));
        let dlid_wave = 100_u32;
        let dlid_inst = dlid_wave + u32::try_from(dls.waves.len()).unwrap() + 10;
        let mut bufs: Vec<Vec<u8>> = Vec::new();
        for (i, wave) in dls.waves.iter().enumerate() {
            let size = wave_download_alloc_size(wave, app);
            let mut buf = vec![MaybeUninit::new(0xCC_u8); size];
            pack_wave_download(
                &mut buf,
                wave,
                dlid_wave + u32::try_from(i).unwrap(),
                u32::try_from(size).unwrap(),
            );
            // SAFETY: `buf` was initialized with `0xCC` above, and `pack_wave_download` only
            // writes initialized bytes into it.
            bufs.push(buf.iter().map(|b| unsafe { b.assume_init() }).collect());
        }
        for i in 0..dls.instruments.len() {
            let (offsets, size) = instrument_download_size(&dls, i);
            let mut buf = vec![MaybeUninit::new(0xCC_u8); size];
            pack_instrument_download(
                &mut buf,
                &dls,
                i,
                dlid_wave,
                dlid_inst,
                offsets,
                u32::try_from(size).unwrap(),
            );
            // SAFETY: `buf` was initialized with `0xCC` above, and `pack_instrument_download`
            // only writes initialized bytes into it.
            bufs.push(buf.iter().map(|b| unsafe { b.assume_init() }).collect());
        }
        let mut line = format!("valid_app{app} 0 {}", bufs.len());
        for buf in &bufs {
            let _ = write!(line, " {}:{:016x}", buf.len(), fnv(buf));
        }
        actual.push((format!("valid_app{app}"), line));
    }

    let missing_path = dir.path().join("missing.dls");
    let mut missing = DlsFile::default();
    actual.push((
        "missing".to_owned(),
        format!(
            "missing {}",
            u8::from(missing.load_file(missing_path.to_str().unwrap().as_bytes()))
        ),
    ));

    let mut wrong_cnt = data;
    wrong_cnt[20] = 9;
    for (tag, bytes) in [
        ("empty", &[][..]),
        ("bad_riff", b"XIFF\x04\x00\x00\x00DLS "),
        ("bad_dls", b"RIFF\x04\x00\x00\x00WAVE"),
        ("wrong_count", wrong_cnt.as_slice()),
    ] {
        std::fs::write(&path, bytes).unwrap();
        let mut d = DlsFile::default();
        actual.push((
            tag.to_owned(),
            format!("{tag} {}", u8::from(d.load_file(path_bytes))),
        ));
    }

    assert_eq!(oracle::check(&sections, "dls", actual), 7);
}

/* ---------- Part 3: dmusic playback loop oracle ---------- */

type StepAction = fn(&mut MockDMusicOut);

#[derive(Default)]
struct MockDMusicFlags {
    shutdown: bool,
    playing: bool,
    do_start: bool,
}

struct MockDMusicOut {
    clocks: Vec<i64>,
    clock_idx: usize,
    wait_steps: Vec<(bool, Option<StepAction>)>,
    wait_idx: usize,
    oom_struct_at: usize,
    struct_calls: usize,
    oom_unstruct_at: usize,
    unstruct_calls: usize,
    used: u32,
    flags: MockDMusicFlags,
    do_stop: bool,
    preload_time: i32,
    new_volume: u8,
    next_file: MidiFile,
    next_segment: PlaybackSegment,
    events: Vec<String>,
}

impl DMusicOutput for MockDMusicOut {
    fn get_time(&mut self) -> i64 {
        if self.clock_idx < self.clocks.len() {
            let v = self.clocks[self.clock_idx];
            self.clock_idx += 1;
            v
        } else {
            *self.clocks.last().unwrap()
        }
    }
    fn wait_event(&mut self, timeout_ms: u32) -> bool {
        self.events.push(format!("WAIT:{timeout_ms}"));
        let (signaled, action) = self.wait_steps[self.wait_idx];
        self.wait_idx += 1;
        if let Some(action) = action {
            action(self);
        }
        signaled
    }
    fn pack_structured(&mut self, rt: i64, channel_group: u32, msg: u32) -> bool {
        let call = self.struct_calls;
        self.struct_calls += 1;
        if call == self.oom_struct_at {
            return false;
        }
        self.events
            .push(format!("ST:{rt}:{channel_group}:{msg:06x}"));
        self.used += 16;
        true
    }
    fn pack_unstructured(&mut self, rt: i64, channel_group: u32, data: &[u8]) -> bool {
        let call = self.unstruct_calls;
        self.unstruct_calls += 1;
        if call == self.oom_unstruct_at {
            return false;
        }
        self.events
            .push(format!("UN:{rt}:{channel_group}:{}", hex(data)));
        self.used += u32::try_from(data.len()).unwrap();
        true
    }
    fn get_used_bytes(&mut self) -> u32 {
        self.used
    }
    fn play_and_flush(&mut self) {
        self.events.push("PLAY".to_owned());
        self.events.push("FLUSH".to_owned());
        self.used = 0;
    }
    fn sleep(&mut self, ms: u32) {
        self.events.push(format!("SLEEP:{ms}"));
    }
    fn release_clock(&mut self) {
        self.events.push("CLOCK_REL".to_owned());
    }
    fn is_shutdown(&self) -> bool {
        self.flags.shutdown
    }
    fn is_do_stop(&self) -> bool {
        self.do_stop
    }
    fn is_do_start(&self) -> bool {
        self.flags.do_start
    }
    fn is_playing(&self) -> bool {
        self.flags.playing
    }
    fn set_playing(&mut self, playing: bool) {
        self.flags.playing = playing;
    }
    fn clear_do_stop(&mut self) {
        self.do_stop = false;
    }
    fn set_do_stop(&mut self) {
        self.do_stop = true;
    }
    fn preload_time(&self) -> i32 {
        self.preload_time
    }
    fn new_volume(&self) -> u8 {
        self.new_volume
    }
    fn take_next_song(
        &mut self,
        current_file: &mut MidiFile,
        current_segment: &mut PlaybackSegment,
    ) {
        current_file.move_from(&mut self.next_file);
        std::mem::swap(&mut self.next_segment, current_segment);
        current_segment.start_block = 0;
        self.flags.playing = true;
        self.flags.do_start = false;
    }
}

fn dmusic_wait_steps() -> Vec<(bool, Option<StepAction>)> {
    vec![
        (
            true,
            Some(|m| {
                m.next_file = make_midi_file(vec![
                    (0, 0, vec![0xC0, 0x05, 0xB0, 0x07, 0x64]),
                    (50, 50_000, vec![0x90, 0x3C, 0x40, 0xF0, 0x7E, 0x01, 0xF7]),
                    (100, 300_000, vec![0x90, 0x3E, 0x40]),
                    (200, 320_000, vec![0x80, 0x3C, 0x00]),
                ]);
                m.next_segment = PlaybackSegment {
                    start: 50,
                    end: 0,
                    start_block: 0,
                    r#loop: false,
                };
                m.flags.do_start = true;
            }),
        ),
        (false, Some(|m| m.new_volume = 50)),
        (false, None),
        (false, None),
        (
            true,
            Some(|m| {
                m.next_file = make_midi_file(vec![
                    (0, 0, vec![0xC1, 0x02]),
                    (20, 20_000, vec![0x91, 0x40, 0x50]),
                    (60, 60_000, vec![0x91, 0x42, 0x50]),
                ]);
                m.next_segment = PlaybackSegment {
                    start: 20,
                    end: 60,
                    start_block: 0,
                    r#loop: true,
                };
                m.flags.do_start = true;
            }),
        ),
        (false, None),
        (
            true,
            Some(|m| {
                m.next_file = make_midi_file(vec![
                    (0, 0, vec![0xC2, 0x03]),
                    (20, 20_000, vec![0x92, 0x44, 0x50]),
                    (60, 60_000, vec![0x92, 0x46, 0x50]),
                ]);
                m.next_segment = PlaybackSegment {
                    start: 20,
                    end: 0,
                    start_block: 0,
                    r#loop: true,
                };
                m.flags.do_start = true;
            }),
        ),
        (false, None),
        (true, Some(|m| m.flags.shutdown = true)),
    ]
}

#[test]
fn dmusic_playback_matches_original_oracle() {
    let sections = oracle::parse(ORACLE);
    let mut out = MockDMusicOut {
        clocks: vec![
            1000 * MS_TO_REFTIME,
            1010 * MS_TO_REFTIME,
            1020 * MS_TO_REFTIME,
            1080 * MS_TO_REFTIME,
            1085 * MS_TO_REFTIME,
            1250 * MS_TO_REFTIME,
            1300 * MS_TO_REFTIME,
            2000 * MS_TO_REFTIME,
            2010 * MS_TO_REFTIME,
            2200 * MS_TO_REFTIME,
            2210 * MS_TO_REFTIME,
            3000 * MS_TO_REFTIME,
            3010 * MS_TO_REFTIME,
            3200 * MS_TO_REFTIME,
            3210 * MS_TO_REFTIME,
            3300 * MS_TO_REFTIME,
        ],
        clock_idx: 0,
        wait_steps: dmusic_wait_steps(),
        wait_idx: 0,
        oom_struct_at: 2,
        struct_calls: 0,
        oom_unstruct_at: 1,
        unstruct_calls: 0,
        used: 0,
        flags: MockDMusicFlags::default(),
        do_stop: false,
        preload_time: 50,
        new_volume: 100,
        next_file: MidiFile::new(),
        next_segment: PlaybackSegment::default(),
        events: Vec::new(),
    };

    run_playback_loop(&mut out);

    let actual = out
        .events
        .into_iter()
        .enumerate()
        .map(|(i, e)| (format!("event {i}"), e));
    let count = oracle::check(&sections, "dmusic", actual);
    assert!(count > 200);
}
