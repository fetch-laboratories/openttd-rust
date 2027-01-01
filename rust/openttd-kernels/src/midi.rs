/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Declarations for MIDI data (`music/midi.h`): those that Rust uses, plus the shared playback
//! segment, volume scaling and block-event decoder used by `win32_m` and `dmusic`.

/// Header of a Standard MIDI File
#[cfg(any(windows, test))]
pub(crate) struct SMFHeader {
    pub(crate) format: u16,
    pub(crate) tracks: u16,
    pub(crate) tickdiv: u16,
}

/// `MidiStatus`: MIDI status byte codes
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MidiStatus(pub(crate) u8);
impl MidiStatus {
    /* Bytes with top bit unset are data bytes i.e. not status bytes */
    /* Channel status messages, require channel number in lower nibble */
    pub(crate) const MIDIST_NOTEOFF: Self = Self(0x80);
    pub(crate) const MIDIST_NOTEON: Self = Self(0x90);
    pub(crate) const MIDIST_POLYPRESS: Self = Self(0xA0);
    pub(crate) const MIDIST_CONTROLLER: Self = Self(0xB0);
    pub(crate) const MIDIST_PROGCHG: Self = Self(0xC0);
    pub(crate) const MIDIST_CHANPRESS: Self = Self(0xD0);
    pub(crate) const MIDIST_PITCHBEND: Self = Self(0xE0);
    /* Full byte status messages */
    pub(crate) const MIDIST_SYSEX: Self = Self(0xF0);
    #[cfg(any(windows, test))]
    pub(crate) const MIDIST_TC_QFRAME: Self = Self(0xF1);
    #[cfg(any(windows, test))]
    pub(crate) const MIDIST_SONGPOSPTR: Self = Self(0xF2);
    #[cfg(any(windows, test))]
    pub(crate) const MIDIST_SONGSEL: Self = Self(0xF3);
    /// only occurs in realtime data
    pub(crate) const MIDIST_ENDSYSEX: Self = Self(0xF7);
    /// only occurs in SMF data
    #[cfg(any(windows, test))]
    pub(crate) const MIDIST_SMF_ESCAPE: Self = Self(0xF7);
    /// only occurs in SMF data
    pub(crate) const MIDIST_SMF_META: Self = Self(0xFF);

    /// The code of a channel message without its channel, `status & 0xF0`.
    pub(crate) const fn message(self) -> Self {
        Self(self.0 & 0xF0)
    }

    /// The byte of the message for the channel `channel`, below 16.
    pub(crate) const fn on(self, channel: u8) -> u8 {
        self.0 + channel
    }
}

/// `MidiController`: MIDI controller numbers.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MidiController(pub(crate) u8);
impl MidiController {
    /* Standard continuous controllers (MSB control) */
    #[cfg(any(windows, test))]
    pub(crate) const MIDICT_CHANVOLUME: Self = Self(7);
    /* Switch controllers */
    #[cfg(any(windows, test))]
    pub(crate) const MIDICT_SUSTAINSW: Self = Self(64);
    /* Standard low-resolution controllers */
    pub(crate) const MIDICT_EFFECTS1: Self = Self(91);
    /* Channel mode messages */
    #[cfg(any(windows, test))]
    pub(crate) const MIDICT_MODE_RESETALLCTRL: Self = Self(121);
    #[cfg(any(windows, test))]
    pub(crate) const MIDICT_MODE_ALLNOTESOFF: Self = Self(123);
    pub(crate) const MIDICT_MODE_MONO: Self = Self(126);
}

/// `MidiSysexMessage`: well-known MIDI system exclusive message values for use with
/// [`midi_get_standard_sysex_message`].
#[cfg(any(windows, test))]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MidiSysexMessage(u8);
#[cfg(any(windows, test))]
impl MidiSysexMessage {
    /// Reset device to General MIDI defaults
    pub(crate) const RESET_GM: Self = Self(0);
    /// Reset device to (Roland) General Standard defaults
    pub(crate) const RESET_GS: Self = Self(1);
    /// Reset device to (Yamaha) XG defaults
    pub(crate) const RESET_XG: Self = Self(2);
    /// Set up Roland `SoundCanvas` reverb room as TTD does
    pub(crate) const ROLAND_SET_REVERB: Self = Self(3);
}

/// `MidiGetStandardSysexMessage`: retrieve a well-known MIDI system exclusive message.
#[cfg(any(windows, test))]
pub(crate) fn midi_get_standard_sysex_message(msg: MidiSysexMessage) -> &'static [u8] {
    static RESET_GM_SYSEX: [u8; 6] = [0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7];
    static RESET_GS_SYSEX: [u8; 11] = [
        0xF0, 0x41, 0x10, 0x42, 0x12, 0x40, 0x00, 0x7F, 0x00, 0x41, 0xF7,
    ];
    static RESET_XG_SYSEX: [u8; 9] = [0xF0, 0x43, 0x10, 0x4C, 0x00, 0x00, 0x7E, 0x00, 0xF7];
    static ROLAND_REVERB_SYSEX: [u8; 17] = [
        0xF0, 0x41, 0x10, 0x42, 0x12, 0x40, 0x01, 0x30, 0x02, 0x04, 0x00, 0x40, 0x40, 0x00, 0x00,
        0x09, 0xF7,
    ];

    match msg {
        MidiSysexMessage::RESET_GM => &RESET_GM_SYSEX,
        MidiSysexMessage::RESET_GS => &RESET_GS_SYSEX,
        MidiSysexMessage::RESET_XG => &RESET_XG_SYSEX,
        MidiSysexMessage::ROLAND_SET_REVERB => &ROLAND_REVERB_SYSEX,
        _ => crate::services_assert::not_reached(),
    }
}

/// `ScaleVolume`: scale a channel volume by the user volume setting (`original * scale / 127`).
#[cfg(any(windows, test))]
#[expect(
    clippy::cast_possible_truncation,
    reason = "matches C++ (uint8_t)(original * scale / 127) truncation (win32_m.cpp, dmusic.cpp)"
)]
pub(crate) const fn scale_volume(original: u8, scale: u8) -> u8 {
    ((original as u16 * scale as u16) / 127) as u8
}

/// `PlaybackSegment`: segment info for current or upcoming playback (`win32_m.cpp`, `dmusic.cpp`).
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlaybackSegment {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) start_block: usize,
    pub(crate) r#loop: bool,
}

/// One decoded event yielded by [`dispatch_block`].
#[cfg(any(windows, test))]
pub(crate) enum MidiEvent<'a> {
    /// A 2- or 3-byte channel message (`status`, `p1`, `p2`).
    Channel(u8, u8, u8),
    /// A `SysEx` payload slice starting after `MIDIST_SYSEX` (`0xF0`) through `MIDIST_ENDSYSEX`.
    Sysex(&'a [u8]),
}

/// Decode and dispatch every MIDI event in `data` (`win32_m.cpp:243–309`, `dmusic.cpp:727–793`).
///
/// Updates `channel_volumes` and scales `MIDICT_CHANVOLUME` messages by `current_volume`.
/// For `MIDIST_SYSEX`, yields the slice after the `0xF0` status byte up to and including
/// `MIDIST_ENDSYSEX` (bounded to the remaining slice to prevent out-of-bounds reads on malformed
/// escape sequences).
#[cfg(any(windows, test))]
pub(crate) fn dispatch_block<'a>(
    mut data: &'a [u8],
    channel_volumes: &mut [u8; 16],
    current_volume: u8,
    mut emit: impl FnMut(MidiEvent<'a>),
) {
    let mut last_status = 0_u8;
    while !data.is_empty() {
        /* MidiFile ought to have converted everything out of running status,
         * but handle it anyway just to be safe */
        let mut status = data[0];
        if status & 0x80 != 0 {
            last_status = status;
            data = &data[1..];
        } else {
            status = last_status;
        }
        match MidiStatus(status).message() {
            MidiStatus::MIDIST_PROGCHG | MidiStatus::MIDIST_CHANPRESS => {
                /* 2 byte channel messages */
                let Some((&p1, rest)) = data.split_first() else {
                    break;
                };
                emit(MidiEvent::Channel(status, p1, 0));
                data = rest;
            }
            MidiStatus::MIDIST_NOTEOFF
            | MidiStatus::MIDIST_NOTEON
            | MidiStatus::MIDIST_POLYPRESS
            | MidiStatus::MIDIST_PITCHBEND => {
                /* 3 byte channel messages */
                let Some((&[p1, p2], rest)) = data.split_first_chunk::<2>() else {
                    break;
                };
                emit(MidiEvent::Channel(status, p1, p2));
                data = rest;
            }
            MidiStatus::MIDIST_CONTROLLER => {
                /* controller change */
                let Some((&[p1, p2], rest)) = data.split_first_chunk::<2>() else {
                    break;
                };
                if p1 == MidiController::MIDICT_CHANVOLUME.0 {
                    /* volume controller, adjust for user volume */
                    channel_volumes[usize::from(status & 0x0F)] = p2;
                    let vol = scale_volume(p2, current_volume);
                    emit(MidiEvent::Channel(status, p1, vol));
                } else {
                    /* handle other controllers normally */
                    emit(MidiEvent::Channel(status, p1, p2));
                }
                data = rest;
            }
            MidiStatus::MIDIST_SYSEX => {
                /* system messages */
                match MidiStatus(status) {
                    MidiStatus::MIDIST_SYSEX => {
                        /* system exclusive: find end of message, including sysex end byte */
                        let end = data
                            .iter()
                            .position(|&b| b == MidiStatus::MIDIST_ENDSYSEX.0)
                            .map_or(data.len(), |pos| pos + 1);
                        let (sysex, rest) = data.split_at(end);
                        emit(MidiEvent::Sysex(sysex));
                        data = rest;
                    }
                    MidiStatus::MIDIST_TC_QFRAME | MidiStatus::MIDIST_SONGSEL => {
                        /* time code quarter frame / song select */
                        data = data.get(1..).unwrap_or_default();
                    }
                    MidiStatus::MIDIST_SONGPOSPTR => {
                        /* song position pointer */
                        data = data.get(2..).unwrap_or_default();
                    }
                    _ => { /* remaining have no data bytes */ }
                }
            }
            _ => break,
        }
    }
}
