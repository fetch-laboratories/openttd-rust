/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Declarations for MIDI data (`music/midi.h`): those that Rust uses.

/// Header of a Standard MIDI File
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
    /// only occurs in realtime data
    pub(crate) const MIDIST_ENDSYSEX: Self = Self(0xF7);
    /// only occurs in SMF data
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
    /* Standard low-resolution controllers */
    pub(crate) const MIDICT_EFFECTS1: Self = Self(91);
    /* Channel mode messages */
    pub(crate) const MIDICT_MODE_MONO: Self = Self(126);
}
