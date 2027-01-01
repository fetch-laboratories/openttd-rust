/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! DLS (Downloadable Sounds) RIFF parser and `DirectMusic` download-buffer packer (`music/dmusic.cpp`).
//!
//! Uses fixed-width little-endian fields matching Windows LLP64 (`DWORD`/`ULONG`/`LONG` = 32-bit)
//! so the parser and buffer packer compile and are verified against the pinned original on Linux.

use crate::debug::{Bytes, Char, debug};
use crate::services_assert::native_assert;
use crate::stdio::{FileHandle, SEEK_CUR};
use std::ffi::c_long;
use std::mem::MaybeUninit;

const FOURCC_RIFF: u32 = u32::from_le_bytes(*b"RIFF");
const FOURCC_LIST: u32 = u32::from_le_bytes(*b"LIST");
const FOURCC_DLS: u32 = u32::from_le_bytes(*b"DLS ");
const FOURCC_COLH: u32 = u32::from_le_bytes(*b"colh");
const FOURCC_LINS: u32 = u32::from_le_bytes(*b"lins");
const FOURCC_INS: u32 = u32::from_le_bytes(*b"ins ");
const FOURCC_INSH: u32 = u32::from_le_bytes(*b"insh");
const FOURCC_LRGN: u32 = u32::from_le_bytes(*b"lrgn");
const FOURCC_RGN: u32 = u32::from_le_bytes(*b"rgn ");
const FOURCC_RGNH: u32 = u32::from_le_bytes(*b"rgnh");
const FOURCC_LART: u32 = u32::from_le_bytes(*b"lart");
const FOURCC_ART1: u32 = u32::from_le_bytes(*b"art1");
const FOURCC_WLNK: u32 = u32::from_le_bytes(*b"wlnk");
const FOURCC_WSMP: u32 = u32::from_le_bytes(*b"wsmp");
const FOURCC_WVPL: u32 = u32::from_le_bytes(*b"wvpl");
const FOURCC_WAVE: u32 = u32::from_le_bytes(*b"wave");
const FOURCC_PTBL: u32 = u32::from_le_bytes(*b"ptbl");
const FOURCC_INFO: u32 = u32::from_le_bytes(*b"INFO");
const FOURCC_FMT: u32 = u32::from_le_bytes(*b"fmt ");
const FOURCC_DATA: u32 = u32::from_le_bytes(*b"data");

/// `DMUS_DOWNLOADINFO_WAVE`.
pub(crate) const DMUS_DOWNLOADINFO_WAVE: u32 = 2;
/// `DMUS_DOWNLOADINFO_INSTRUMENT2`.
pub(crate) const DMUS_DOWNLOADINFO_INSTRUMENT2: u32 = 3;
/// `F_INSTRUMENT_DRUMS`.
pub(crate) const F_INSTRUMENT_DRUMS: u32 = 0x8000_0000;

/* Pinned binary sizes matching Windows SDK `dls1.h`, `dmdls.h`, `mmreg.h`, and `dmusic.cpp`
 * (`static_assert`ed in `src/rust/services_constants.cpp`). */
const CHUNK_HEADER_SIZE: usize = 8;
const DLS_HEADER_SIZE: usize = 4;
const RGN_HEADER_SIZE: usize = 12;
const INST_HEADER_SIZE: usize = 12;
const WAVE_LINK_SIZE: usize = 12;
const WSMPL_SIZE: usize = 20;
const WLOOP_SIZE: usize = 16;
const CONNECTION_SIZE: usize = 12;
const CONNECTION_LIST_SIZE: usize = 8;
const POOL_TABLE_SIZE: usize = 8;
const POOL_CUE_SIZE: usize = 4;
const PCM_WAVE_FORMAT_SIZE: usize = 16;
const DMUS_DOWNLOADINFO_SIZE: usize = 16;
const DMUS_WAVE_SIZE: usize = 32;
const DMUS_WAVEDATA_SIZE: usize = 8;
const DMUS_INSTRUMENT_SIZE: usize = 24;
const DMUS_REGION_SIZE: usize = 72;
const DMUS_ARTICULATION2_SIZE: usize = 12;
/// `sizeof(WAVE_DOWNLOAD)`.
pub(crate) const WAVE_DOWNLOAD_SIZE: usize =
    DMUS_DOWNLOADINFO_SIZE + 8 + DMUS_WAVE_SIZE + DMUS_WAVEDATA_SIZE;
/// `offsetof(WAVE_DOWNLOAD, dmWave)`.
const WAVE_DOWNLOAD_DM_WAVE_OFFSET: u32 = 24;
/// `offsetof(WAVE_DOWNLOAD, dmWaveData)`.
const WAVE_DOWNLOAD_DM_WAVE_DATA_OFFSET: u32 = 56;
/// `offsetof(WAVE_DOWNLOAD, dmWaveData) + offsetof(DMUS_WAVEDATA, byData)`.
const WAVE_DOWNLOAD_BY_DATA_OFFSET: usize = 60;

/// `ChunkHeader`: a RIFF chunk header.
#[derive(Clone, Copy, Debug, Default)]
struct ChunkHeader {
    /// Chunk type.
    r#type: u32,
    /// Length of the chunk, not including the chunk header itself.
    length: u32,
}

/// `WAVEFORMAT`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WaveFormat {
    pub(crate) w_format_tag: u16,
    pub(crate) n_channels: u16,
    pub(crate) n_samples_per_sec: u32,
    pub(crate) n_avg_bytes_per_sec: u32,
    pub(crate) n_block_align: u16,
}

/// `PCMWAVEFORMAT`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PcmWaveFormat {
    pub(crate) wf: WaveFormat,
    pub(crate) w_bits_per_sample: u16,
}

/// `RGNRANGE`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RgnRange {
    pub(crate) us_low: u16,
    pub(crate) us_high: u16,
}

/// `RGNHEADER`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RgnHeader {
    pub(crate) range_key: RgnRange,
    pub(crate) range_velocity: RgnRange,
    pub(crate) fus_options: u16,
    pub(crate) us_key_group: u16,
}

/// `MIDILOCALE`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MidiLocale {
    pub(crate) ul_bank: u32,
    pub(crate) ul_instrument: u32,
}

/// `INSTHEADER` (`cRegions` at bytes 0..4 is discarded after reading).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct InstHeader {
    pub(crate) locale: MidiLocale,
}

/// `WAVELINK`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WaveLink {
    pub(crate) fus_options: u16,
    pub(crate) us_phase_group: u16,
    pub(crate) ul_channel: u32,
    pub(crate) ul_table_index: u32,
}

/// `WSMPL`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wsmpl {
    pub(crate) cb_size: u32,
    pub(crate) us_unity_note: u16,
    pub(crate) s_fine_tune: i16,
    pub(crate) l_attenuation: i32,
    pub(crate) ful_options: u32,
    pub(crate) c_sample_loops: u32,
}

/// `WLOOP`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wloop {
    pub(crate) cb_size: u32,
    pub(crate) ul_type: u32,
    pub(crate) ul_start: u32,
    pub(crate) ul_length: u32,
}

/// `CONNECTION`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Connection {
    pub(crate) us_source: u16,
    pub(crate) us_control: u16,
    pub(crate) us_destination: u16,
    pub(crate) us_transform: u16,
    pub(crate) l_scale: i32,
}

/// `CONNECTIONLIST`.
#[derive(Clone, Copy, Debug, Default)]
struct ConnectionList {
    cb_size: u32,
    c_connections: u32,
}

/// `POOLTABLE`.
#[derive(Clone, Copy, Debug, Default)]
struct PoolTable {
    cb_size: u32,
    c_cues: u32,
}

/// `POOLCUE`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PoolCue {
    pub(crate) ul_offset: u32,
}

/// `DLSFile::DLSRegion`: an instrument region maps a note range to wave data.
#[derive(Clone, Debug, Default)]
pub(crate) struct DlsRegion {
    pub(crate) hdr: RgnHeader,
    pub(crate) wave: WaveLink,
    pub(crate) wave_sample: Wsmpl,
    pub(crate) wave_loops: Vec<Wloop>,
    pub(crate) articulators: Vec<Connection>,
}

/// `DLSFile::DLSInstrument`: instrument definition read from a DLS file.
#[derive(Clone, Debug, Default)]
pub(crate) struct DlsInstrument {
    pub(crate) hdr: InstHeader,
    pub(crate) articulators: Vec<Connection>,
    pub(crate) regions: Vec<DlsRegion>,
}

/// `DLSFile::DLSWave`: wave data definition from a DLS file.
#[derive(Clone, Debug, Default)]
pub(crate) struct DlsWave {
    pub(crate) file_offset: c_long,
    pub(crate) fmt: PcmWaveFormat,
    pub(crate) data: Vec<u8>,
    pub(crate) wave_sample: Wsmpl,
    pub(crate) wave_loops: Vec<Wloop>,
}

/// `DLSFile`: a parsed DLS collection.
#[derive(Clone, Debug, Default)]
pub(crate) struct DlsFile {
    pub(crate) instruments: Vec<DlsInstrument>,
    pub(crate) pool_cues: Vec<PoolCue>,
    pub(crate) waves: Vec<DlsWave>,
}

/// Read an exact fixed-size byte array from `f`.
fn read_exact<const N: usize>(f: &mut FileHandle) -> Option<[u8; N]> {
    let mut buf = [0_u8; N];
    (f.read(&mut buf) == N).then_some(buf)
}

fn le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn le_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

fn le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn le_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u32(f: &mut FileHandle) -> Option<u32> {
    read_exact::<4>(f).map(u32::from_le_bytes)
}

fn read_chunk_header(f: &mut FileHandle) -> Option<ChunkHeader> {
    let b = read_exact::<CHUNK_HEADER_SIZE>(f)?;
    Some(ChunkHeader {
        r#type: le_u32(&b, 0),
        length: le_u32(&b, 4),
    })
}

fn read_rgn_header(f: &mut FileHandle) -> Option<RgnHeader> {
    let b = read_exact::<RGN_HEADER_SIZE>(f)?;
    Some(RgnHeader {
        range_key: RgnRange {
            us_low: le_u16(&b, 0),
            us_high: le_u16(&b, 2),
        },
        range_velocity: RgnRange {
            us_low: le_u16(&b, 4),
            us_high: le_u16(&b, 6),
        },
        fus_options: le_u16(&b, 8),
        us_key_group: le_u16(&b, 10),
    })
}

fn read_inst_header(f: &mut FileHandle) -> Option<InstHeader> {
    let b = read_exact::<INST_HEADER_SIZE>(f)?;
    let _c_regions = le_u32(&b, 0);
    Some(InstHeader {
        locale: MidiLocale {
            ul_bank: le_u32(&b, 4),
            ul_instrument: le_u32(&b, 8),
        },
    })
}

fn read_wave_link(f: &mut FileHandle) -> Option<WaveLink> {
    let b = read_exact::<WAVE_LINK_SIZE>(f)?;
    Some(WaveLink {
        fus_options: le_u16(&b, 0),
        us_phase_group: le_u16(&b, 2),
        ul_channel: le_u32(&b, 4),
        ul_table_index: le_u32(&b, 8),
    })
}

fn read_wsmpl(f: &mut FileHandle) -> Option<Wsmpl> {
    let b = read_exact::<WSMPL_SIZE>(f)?;
    Some(Wsmpl {
        cb_size: le_u32(&b, 0),
        us_unity_note: le_u16(&b, 4),
        s_fine_tune: le_i16(&b, 6),
        l_attenuation: le_i32(&b, 8),
        ful_options: le_u32(&b, 12),
        c_sample_loops: le_u32(&b, 16),
    })
}

fn read_wloop(f: &mut FileHandle) -> Option<Wloop> {
    let b = read_exact::<WLOOP_SIZE>(f)?;
    Some(Wloop {
        cb_size: le_u32(&b, 0),
        ul_type: le_u32(&b, 4),
        ul_start: le_u32(&b, 8),
        ul_length: le_u32(&b, 12),
    })
}

fn read_connection(f: &mut FileHandle) -> Option<Connection> {
    let b = read_exact::<CONNECTION_SIZE>(f)?;
    Some(Connection {
        us_source: le_u16(&b, 0),
        us_control: le_u16(&b, 2),
        us_destination: le_u16(&b, 4),
        us_transform: le_u16(&b, 6),
        l_scale: le_i32(&b, 8),
    })
}

fn read_connection_list(f: &mut FileHandle) -> Option<ConnectionList> {
    let b = read_exact::<CONNECTION_LIST_SIZE>(f)?;
    Some(ConnectionList {
        cb_size: le_u32(&b, 0),
        c_connections: le_u32(&b, 4),
    })
}

fn read_pool_table(f: &mut FileHandle) -> Option<PoolTable> {
    let b = read_exact::<POOL_TABLE_SIZE>(f)?;
    Some(PoolTable {
        cb_size: le_u32(&b, 0),
        c_cues: le_u32(&b, 4),
    })
}

fn read_pcm_wave_format(f: &mut FileHandle) -> Option<PcmWaveFormat> {
    let b = read_exact::<PCM_WAVE_FORMAT_SIZE>(f)?;
    Some(PcmWaveFormat {
        wf: WaveFormat {
            w_format_tag: le_u16(&b, 0),
            n_channels: le_u16(&b, 2),
            n_samples_per_sec: le_u32(&b, 4),
            n_avg_bytes_per_sec: le_u32(&b, 8),
            n_block_align: le_u16(&b, 12),
        },
        w_bits_per_sample: le_u16(&b, 14),
    })
}

/// Log an ignored `FourCC` chunk or list type at debug level 7.
fn log_ignored_chunk(kind: &str, fourcc: u32) {
    let [c0, c1, c2, c3] = fourcc.to_le_bytes();
    debug!(
        driver,
        7,
        "DLS: Ignoring {kind} {}{}{}{}",
        Char(c0),
        Char(c1),
        Char(c2),
        Char(c3)
    );
}

/// Seek relative to the current position by `(size as usize).wrapping_sub(subtract)`, matching C++
/// `fseek(f, size - sizeof(...), SEEK_CUR)`.
fn seek_extra(f: &mut FileHandle, size: u32, subtract: usize) {
    f.seek((size as usize).wrapping_sub(subtract), SEEK_CUR);
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "DLS chunk header and FourCC sizes fit in DWORD (dmusic.cpp)"
)]
const CHUNK_HEADER_U32: u32 = CHUNK_HEADER_SIZE as u32;

impl DlsFile {
    /// `DLSFile::ReadDLSArticulation`: load an articulation structure from a DLS file.
    fn read_dls_articulation(
        f: &mut FileHandle,
        mut list_length: u32,
        out: &mut Vec<Connection>,
    ) -> bool {
        while list_length > 0 {
            let Some(chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_ART1 {
                let Some(conns) = read_connection_list(f) else {
                    return false;
                };
                seek_extra(f, conns.cb_size, CONNECTION_LIST_SIZE);

                /* Read all defined articulations. */
                for _ in 0..conns.c_connections {
                    let Some(con) = read_connection(f) else {
                        return false;
                    };
                    out.push(con);
                }
            } else {
                f.seek(chunk.length as usize, SEEK_CUR);
            }
        }

        true
    }

    /// `DLSFile::ReadDLSRegion`: load a single region from a DLS file.
    fn read_dls_region(f: &mut FileHandle, mut list_length: u32, out: &mut Vec<DlsRegion>) -> bool {
        out.push(DlsRegion::default());
        let region = out.last_mut().expect("just pushed");

        /* Set default values. */
        region.wave_sample.cb_size = 0;

        while list_length > 0 {
            let Some(mut chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                /* Unwrap list header. */
                let Some(list_type) = read_u32(f) else {
                    return false;
                };
                chunk.r#type = list_type;
                chunk.length = chunk.length.wrapping_sub(4);
            }

            match chunk.r#type {
                FOURCC_RGNH => {
                    let Some(hdr) = read_rgn_header(f) else {
                        return false;
                    };
                    region.hdr = hdr;
                }
                FOURCC_WSMP => {
                    let Some(wsmp) = read_wsmpl(f) else {
                        return false;
                    };
                    region.wave_sample = wsmp;
                    seek_extra(f, region.wave_sample.cb_size, WSMPL_SIZE);

                    /* Read all defined sample loops. */
                    for _ in 0..region.wave_sample.c_sample_loops {
                        let Some(lp) = read_wloop(f) else {
                            return false;
                        };
                        region.wave_loops.push(lp);
                    }
                }
                FOURCC_WLNK => {
                    let Some(wlnk) = read_wave_link(f) else {
                        return false;
                    };
                    region.wave = wlnk;
                }
                FOURCC_LART => {
                    // List chunk
                    if !Self::read_dls_articulation(f, chunk.length, &mut region.articulators) {
                        return false;
                    }
                }
                FOURCC_INFO => {
                    /* We don't care about info stuff. */
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
                _ => {
                    log_ignored_chunk("unknown chunk", chunk.r#type);
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
            }
        }

        true
    }

    /// `DLSFile::ReadDLSRegionList`: load a list of regions from a DLS file.
    fn read_dls_region_list(
        f: &mut FileHandle,
        mut list_length: u32,
        instrument: &mut DlsInstrument,
    ) -> bool {
        while list_length > 0 {
            let Some(chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                let Some(list_type) = read_u32(f) else {
                    return false;
                };

                if list_type == FOURCC_RGN {
                    // Match `dmusic.cpp:248`, which ignores `ReadDLSRegion`'s return value.
                    let _ = Self::read_dls_region(
                        f,
                        chunk.length.wrapping_sub(4),
                        &mut instrument.regions,
                    );
                } else {
                    log_ignored_chunk("unknown list chunk of type", list_type);
                    seek_extra(f, chunk.length, 4);
                }
            } else {
                log_ignored_chunk("chunk", chunk.r#type);
                f.seek(chunk.length as usize, SEEK_CUR);
            }
        }

        true
    }

    /// `DLSFile::ReadDLSInstrument`: load a single instrument from a DLS file.
    fn read_dls_instrument(&mut self, f: &mut FileHandle, mut list_length: u32) -> bool {
        self.instruments.push(DlsInstrument::default());
        let instrument = self.instruments.last_mut().expect("just pushed");

        while list_length > 0 {
            let Some(mut chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                /* Unwrap list header. */
                let Some(list_type) = read_u32(f) else {
                    return false;
                };
                chunk.r#type = list_type;
                chunk.length = chunk.length.wrapping_sub(4);
            }

            match chunk.r#type {
                FOURCC_INSH => {
                    let Some(hdr) = read_inst_header(f) else {
                        return false;
                    };
                    instrument.hdr = hdr;
                }
                FOURCC_LART => {
                    // List chunk
                    if !Self::read_dls_articulation(f, chunk.length, &mut instrument.articulators) {
                        return false;
                    }
                }
                FOURCC_LRGN => {
                    // List chunk
                    if !Self::read_dls_region_list(f, chunk.length, instrument) {
                        return false;
                    }
                }
                FOURCC_INFO => {
                    /* We don't care about info stuff. */
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
                _ => {
                    log_ignored_chunk("unknown chunk", chunk.r#type);
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
            }
        }

        true
    }

    /// `DLSFile::ReadDLSInstrumentList`: load a list of instruments from a DLS file.
    fn read_dls_instrument_list(&mut self, f: &mut FileHandle, mut list_length: u32) -> bool {
        while list_length > 0 {
            let Some(chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                let Some(list_type) = read_u32(f) else {
                    return false;
                };

                if list_type == FOURCC_INS {
                    debug!(
                        driver,
                        6,
                        "DLS: Reading instrument {}",
                        self.instruments.len()
                    );

                    if !self.read_dls_instrument(f, chunk.length.wrapping_sub(4)) {
                        return false;
                    }
                } else {
                    log_ignored_chunk("unknown list chunk of type", list_type);
                    seek_extra(f, chunk.length, 4);
                }
            } else {
                log_ignored_chunk("chunk", chunk.r#type);
                f.seek(chunk.length as usize, SEEK_CUR);
            }
        }

        true
    }

    /// `DLSFile::ReadDLSWave`: load a single wave from a DLS file.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "WSMPL_SIZE and PCM_WAVE_FORMAT_SIZE fit in u32 (dmusic.cpp)"
    )]
    fn read_dls_wave(&mut self, f: &mut FileHandle, mut list_length: u32, offset: c_long) -> bool {
        self.waves.push(DlsWave::default());
        let wave = self.waves.last_mut().expect("just pushed");

        /* Set default values. */
        wave.wave_sample.cb_size = WSMPL_SIZE as u32;
        wave.wave_sample.us_unity_note = 60;
        wave.file_offset = offset; // Store file offset so we can resolve the wave pool table later on.

        while list_length > 0 {
            let Some(mut chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                /* Unwrap list header. */
                let Some(list_type) = read_u32(f) else {
                    return false;
                };
                chunk.r#type = list_type;
                chunk.length = chunk.length.wrapping_sub(4);
            }

            match chunk.r#type {
                FOURCC_FMT => {
                    let Some(fmt) = read_pcm_wave_format(f) else {
                        return false;
                    };
                    wave.fmt = fmt;
                    if chunk.length > PCM_WAVE_FORMAT_SIZE as u32 {
                        seek_extra(f, chunk.length, PCM_WAVE_FORMAT_SIZE);
                    }
                }
                FOURCC_WSMP => {
                    let Some(wsmp) = read_wsmpl(f) else {
                        return false;
                    };
                    wave.wave_sample = wsmp;
                    seek_extra(f, wave.wave_sample.cb_size, WSMPL_SIZE);

                    /* Read all defined sample loops. */
                    for _ in 0..wave.wave_sample.c_sample_loops {
                        let Some(lp) = read_wloop(f) else {
                            return false;
                        };
                        wave.wave_loops.push(lp);
                    }
                }
                FOURCC_DATA => {
                    wave.data.resize(chunk.length as usize, 0);
                    if f.read(&mut wave.data) != wave.data.len() {
                        return false;
                    }
                }
                FOURCC_INFO => {
                    /* We don't care about info stuff. */
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
                _ => {
                    log_ignored_chunk("unknown chunk", chunk.r#type);
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
            }
        }

        true
    }

    /// `DLSFile::ReadDLSWaveList`: load a list of waves from a DLS file.
    fn read_dls_wave_list(&mut self, f: &mut FileHandle, mut list_length: u32) -> bool {
        let base_offset = f.tell();

        while list_length > 0 {
            let chunk_offset = f.tell();

            let Some(chunk) = read_chunk_header(f) else {
                return false;
            };
            list_length = list_length.wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                let Some(list_type) = read_u32(f) else {
                    return false;
                };

                if list_type == FOURCC_WAVE {
                    debug!(driver, 6, "DLS: Reading wave {}", self.waves.len());

                    if !self.read_dls_wave(
                        f,
                        chunk.length.wrapping_sub(4),
                        chunk_offset - base_offset,
                    ) {
                        return false;
                    }
                } else {
                    log_ignored_chunk("unknown list chunk of type", list_type);
                    seek_extra(f, chunk.length, 4);
                }
            } else {
                log_ignored_chunk("chunk", chunk.r#type);
                f.seek(chunk.length as usize, SEEK_CUR);
            }
        }

        true
    }

    /// `DLSFile::LoadFile`: try loading a DLS file into memory.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "wave index cast to ULONG (dmusic.cpp:501)"
    )]
    pub(crate) fn load_file(&mut self, file: &[u8]) -> bool {
        debug!(driver, 2, "DMusic: Try to load DLS file {}", Bytes(file));

        let Some(mut f) = FileHandle::open(file, b"rb") else {
            return false;
        };

        /* Check DLS file header. */
        let Some(mut hdr) = read_chunk_header(&mut f) else {
            return false;
        };
        let Some(dls_type) = read_u32(&mut f) else {
            return false;
        };
        if hdr.r#type != FOURCC_RIFF || dls_type != FOURCC_DLS {
            return false;
        }

        hdr.length = hdr.length.wrapping_sub(4);

        debug!(driver, 2, "DMusic: Parsing DLS file");

        let mut c_instruments = 0_u32;

        /* Iterate over all chunks in the file. */
        while hdr.length > 0 {
            let Some(mut chunk) = read_chunk_header(&mut f) else {
                return false;
            };
            hdr.length = hdr
                .length
                .wrapping_sub(chunk.length.wrapping_add(CHUNK_HEADER_U32));

            if chunk.r#type == FOURCC_LIST {
                /* Unwrap list header. */
                let Some(list_type) = read_u32(&mut f) else {
                    return false;
                };
                chunk.r#type = list_type;
                chunk.length = chunk.length.wrapping_sub(4);
            }

            match chunk.r#type {
                FOURCC_COLH => {
                    let Some(b) = read_exact::<DLS_HEADER_SIZE>(&mut f) else {
                        return false;
                    };
                    c_instruments = le_u32(&b, 0);
                }
                FOURCC_LINS => {
                    // List chunk
                    if !self.read_dls_instrument_list(&mut f, chunk.length) {
                        return false;
                    }
                }
                FOURCC_WVPL => {
                    // List chunk
                    if !self.read_dls_wave_list(&mut f, chunk.length) {
                        return false;
                    }
                }
                FOURCC_PTBL => {
                    let Some(ptbl) = read_pool_table(&mut f) else {
                        return false;
                    };
                    seek_extra(&mut f, ptbl.cb_size, POOL_TABLE_SIZE);

                    /* Read all defined cues. */
                    for _ in 0..ptbl.c_cues {
                        let Some(b) = read_exact::<POOL_CUE_SIZE>(&mut f) else {
                            return false;
                        };
                        self.pool_cues.push(PoolCue {
                            ul_offset: le_u32(&b, 0),
                        });
                    }
                }
                FOURCC_INFO => {
                    /* We don't care about info stuff. */
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
                _ => {
                    log_ignored_chunk("unknown chunk", chunk.r#type);
                    f.seek(chunk.length as usize, SEEK_CUR);
                }
            }
        }

        /* Have we read as many instruments as indicated? */
        if c_instruments as usize != self.instruments.len() {
            return false;
        }

        /* Resolve wave pool table. */
        for cue in &mut self.pool_cues {
            if let Some(index) = self
                .waves
                .iter()
                .position(|w| u32::try_from(w.file_offset).ok() == Some(cue.ul_offset))
            {
                cue.ul_offset = index as u32;
            } else {
                cue.ul_offset = 0;
            }
        }

        true
    }
}

fn put_u16(buf: &mut [MaybeUninit<u8>], off: usize, val: u16) {
    buf[off..off + 2].write_copy_of_slice(&val.to_le_bytes());
}

fn put_i16(buf: &mut [MaybeUninit<u8>], off: usize, val: i16) {
    buf[off..off + 2].write_copy_of_slice(&val.to_le_bytes());
}

fn put_u32(buf: &mut [MaybeUninit<u8>], off: usize, val: u32) {
    buf[off..off + 4].write_copy_of_slice(&val.to_le_bytes());
}

fn put_i32(buf: &mut [MaybeUninit<u8>], off: usize, val: i32) {
    buf[off..off + 4].write_copy_of_slice(&val.to_le_bytes());
}

fn write_wsmpl(buf: &mut [MaybeUninit<u8>], off: usize, wsmp: &Wsmpl) {
    put_u32(buf, off, wsmp.cb_size);
    put_u16(buf, off + 4, wsmp.us_unity_note);
    put_i16(buf, off + 6, wsmp.s_fine_tune);
    put_i32(buf, off + 8, wsmp.l_attenuation);
    put_u32(buf, off + 12, wsmp.ful_options);
    put_u32(buf, off + 16, wsmp.c_sample_loops);
}

fn write_wloop(buf: &mut [MaybeUninit<u8>], off: usize, lp: &Wloop) {
    put_u32(buf, off, lp.cb_size);
    put_u32(buf, off + 4, lp.ul_type);
    put_u32(buf, off + 8, lp.ul_start);
    put_u32(buf, off + 12, lp.ul_length);
}

/// `DownloadArticulationData`: write `DMUS_ARTICULATION2`, `CONNECTIONLIST`, and `CONNECTION`s at
/// `pos`, returning the new byte offset.
#[expect(
    clippy::cast_possible_truncation,
    reason = "CONNECTION_LIST_SIZE and artic.len() fit in ULONG (dmusic.cpp:836)"
)]
fn write_articulation_data(
    buf: &mut [MaybeUninit<u8>],
    mut pos: usize,
    base_offset: u32,
    artic: &[Connection],
) -> usize {
    /* DMUS_ARTICULATION2 */
    put_u32(buf, pos, base_offset.wrapping_add(1));
    put_u32(buf, pos + 4, 0);
    put_u32(buf, pos + 8, 0);
    pos += DMUS_ARTICULATION2_SIZE;

    /* CONNECTIONLIST */
    put_u32(buf, pos, CONNECTION_LIST_SIZE as u32);
    put_u32(buf, pos + 4, artic.len() as u32);
    pos += CONNECTION_LIST_SIZE;

    /* CONNECTION[] */
    for con in artic {
        put_u16(buf, pos, con.us_source);
        put_u16(buf, pos + 2, con.us_control);
        put_u16(buf, pos + 4, con.us_destination);
        put_u16(buf, pos + 6, con.us_transform);
        put_i32(buf, pos + 8, con.l_scale);
        pos += CONNECTION_SIZE;
    }

    pos
}

/// Compute the byte size to allocate for a wave download buffer (`dmusic.cpp:893`).
pub(crate) fn wave_download_alloc_size(wave: &DlsWave, dw_append: u32) -> usize {
    WAVE_DOWNLOAD_SIZE
        + (dw_append as usize) * usize::from(wave.fmt.wf.n_block_align)
        + wave.data.len()
}

/// Fill a `DirectMusic` wave download buffer (`dmusic.cpp:904–915`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "wave data length cast to DWORD (dmusic.cpp:913)"
)]
pub(crate) fn pack_wave_download(
    buf: &mut [MaybeUninit<u8>],
    wave: &DlsWave,
    dlid: u32,
    wave_size: u32,
) {
    /* Fill download data: `*wave = {}`. */
    buf[..WAVE_DOWNLOAD_SIZE].fill(MaybeUninit::new(0));

    /* DMUS_DOWNLOADINFO */
    put_u32(buf, 0, DMUS_DOWNLOADINFO_WAVE);
    put_u32(buf, 4, dlid);
    put_u32(buf, 8, 2);
    put_u32(buf, 12, wave_size);

    /* ulOffsetTable[2] */
    put_u32(buf, 16, WAVE_DOWNLOAD_DM_WAVE_OFFSET);
    put_u32(buf, 20, WAVE_DOWNLOAD_DM_WAVE_DATA_OFFSET);

    /* DMUS_WAVE (at offset 24) */
    put_u32(buf, 32, 1); // ulWaveDataIdx = 1

    /* PCMWAVEFORMAT inside WaveformatEx (at offset 36, cbSize at 52 stays 0) */
    put_u16(buf, 36, wave.fmt.wf.w_format_tag);
    put_u16(buf, 38, wave.fmt.wf.n_channels);
    put_u32(buf, 40, wave.fmt.wf.n_samples_per_sec);
    put_u32(buf, 44, wave.fmt.wf.n_avg_bytes_per_sec);
    put_u16(buf, 48, wave.fmt.wf.n_block_align);
    put_u16(buf, 50, wave.fmt.w_bits_per_sample);

    /* DMUS_WAVEDATA (at offset 56) */
    put_u32(
        buf,
        WAVE_DOWNLOAD_DM_WAVE_DATA_OFFSET as usize,
        wave.data.len() as u32,
    );
    buf[WAVE_DOWNLOAD_BY_DATA_OFFSET..WAVE_DOWNLOAD_BY_DATA_OFFSET + wave.data.len()]
        .write_copy_of_slice(&wave.data);
}

/// Compute `(offset_table_entries, buffer_byte_size)` for an instrument download (`dmusic.cpp:924–952`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "region count cast to DWORD (dmusic.cpp:925)"
)]
pub(crate) fn instrument_download_size(dls: &DlsFile, inst_idx: usize) -> (u32, usize) {
    let inst = &dls.instruments[inst_idx];
    let mut offsets = 1 + inst.regions.len() as u32;

    /* Calculate download size for the instrument. */
    let mut i_size = DMUS_DOWNLOADINFO_SIZE + DMUS_INSTRUMENT_SIZE;
    if !inst.articulators.is_empty() {
        /* Articulations are stored as two chunks, one containing meta data and one with the actual articulation data. */
        offsets += 2;
        i_size += DMUS_ARTICULATION2_SIZE
            + CONNECTION_LIST_SIZE
            + CONNECTION_SIZE * inst.articulators.len();
    }

    for rgn in &inst.regions {
        if !rgn.articulators.is_empty() {
            offsets += 2;
            i_size += DMUS_ARTICULATION2_SIZE
                + CONNECTION_LIST_SIZE
                + CONNECTION_SIZE * rgn.articulators.len();
        }

        /* Region size depends on the number of wave loops. The size of the
         * declared structure already accounts for one loop. */
        let loop_count = if rgn.wave_sample.cb_size != 0 {
            rgn.wave_loops.len()
        } else {
            dls.waves[dls.pool_cues[rgn.wave.ul_table_index as usize].ul_offset as usize]
                .wave_loops
                .len()
        };
        i_size += DMUS_REGION_SIZE - WLOOP_SIZE + WLOOP_SIZE * loop_count;
    }

    i_size += (offsets as usize) * 4;
    (offsets, i_size)
}

/// Fill a `DirectMusic` instrument download buffer (`dmusic.cpp:960–1018`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "buffer offsets and sizes fit in ULONG/DWORD (dmusic.cpp:960–1018)"
)]
pub(crate) fn pack_instrument_download(
    buf: &mut [MaybeUninit<u8>],
    dls: &DlsFile,
    inst_idx: usize,
    dlid_wave: u32,
    dlid_inst: u32,
    offsets: u32,
    inst_size: u32,
) {
    fn push_offset(
        buf: &mut [MaybeUninit<u8>],
        offset_table_base: usize,
        last_offset: &mut u32,
        byte_off: usize,
    ) -> u32 {
        let idx = *last_offset;
        put_u32(buf, offset_table_base + (idx as usize) * 4, byte_off as u32);
        *last_offset += 1;
        idx
    }

    let inst = &dls.instruments[inst_idx];

    /* Fill download header. */
    put_u32(buf, 0, DMUS_DOWNLOADINFO_INSTRUMENT2);
    put_u32(buf, 4, dlid_inst.wrapping_add(inst_idx as u32));
    put_u32(buf, 8, offsets);
    put_u32(buf, 12, inst_size);

    /* Download offset table; contains the offsets of all chunks relative to the buffer start. */
    let offset_table_base = DMUS_DOWNLOADINFO_SIZE;
    let mut pos = offset_table_base + (offsets as usize) * 4;
    let mut last_offset = 0_u32;

    /* Instrument header. */
    let inst_data_pos = pos;
    buf[inst_data_pos..inst_data_pos + DMUS_INSTRUMENT_SIZE].fill(MaybeUninit::new(0));
    push_offset(buf, offset_table_base, &mut last_offset, inst_data_pos);
    let ul_patch = (inst.hdr.locale.ul_bank & F_INSTRUMENT_DRUMS)
        | ((inst.hdr.locale.ul_bank & 0x7F7F) << 8)
        | (inst.hdr.locale.ul_instrument & 0x7F);
    put_u32(buf, inst_data_pos, ul_patch);
    pos += DMUS_INSTRUMENT_SIZE;

    /* Write global articulations. */
    if !inst.articulators.is_empty() {
        let global_art_idx = push_offset(buf, offset_table_base, &mut last_offset, pos);
        push_offset(
            buf,
            offset_table_base,
            &mut last_offset,
            pos + DMUS_ARTICULATION2_SIZE,
        );
        put_u32(buf, inst_data_pos + 8, global_art_idx);

        pos = write_articulation_data(buf, pos, global_art_idx, &inst.articulators);
        native_assert!(pos <= inst_size as usize);
    }

    /* Write out regions. */
    put_u32(buf, inst_data_pos + 4, last_offset);
    for (j, rgn) in inst.regions.iter().enumerate() {
        let rgn_pos = pos;
        push_offset(buf, offset_table_base, &mut last_offset, rgn_pos);

        put_u16(buf, rgn_pos, rgn.hdr.range_key.us_low);
        put_u16(buf, rgn_pos + 2, rgn.hdr.range_key.us_high);
        put_u16(buf, rgn_pos + 4, rgn.hdr.range_velocity.us_low);
        put_u16(buf, rgn_pos + 6, rgn.hdr.range_velocity.us_high);
        put_u16(buf, rgn_pos + 8, rgn.hdr.fus_options);
        put_u16(buf, rgn_pos + 10, rgn.hdr.us_key_group);
        put_u32(buf, rgn_pos + 20, 0); // ulFirstExtCkIdx

        let wave_id = dls.pool_cues[rgn.wave.ul_table_index as usize].ul_offset;
        put_u16(buf, rgn_pos + 24, rgn.wave.fus_options);
        put_u16(buf, rgn_pos + 26, rgn.wave.us_phase_group);
        put_u32(buf, rgn_pos + 28, rgn.wave.ul_channel);
        put_u32(buf, rgn_pos + 32, wave_id.wrapping_add(dlid_wave));

        /* The wave sample data will be taken from the region, if defined, otherwise from the wave itself.
         * Preserves `dmusic.cpp:990–996`, which writes `rgn.wave_sample` into `WSMP` in both branches
         * while choosing `rgn.wave_loops` vs `dls_file.waves[wave_id].wave_loops`. */
        write_wsmpl(buf, rgn_pos + 36, &rgn.wave_sample);
        pos = rgn_pos + 56; // offsetof(DMUS_REGION, WLOOP)
        let loops = if rgn.wave_sample.cb_size != 0 {
            &rgn.wave_loops
        } else {
            &dls.waves[wave_id as usize].wave_loops
        };
        for lp in loops {
            write_wloop(buf, pos, lp);
            pos += WLOOP_SIZE;
        }

        /* Write local articulator data. */
        if rgn.articulators.is_empty() {
            put_u32(buf, rgn_pos + 12, 0);
        } else {
            let region_art_idx = push_offset(buf, offset_table_base, &mut last_offset, pos);
            push_offset(
                buf,
                offset_table_base,
                &mut last_offset,
                pos + DMUS_ARTICULATION2_SIZE,
            );
            put_u32(buf, rgn_pos + 12, region_art_idx);

            pos = write_articulation_data(buf, pos, region_art_idx, &rgn.articulators);
        }
        native_assert!(pos <= inst_size as usize);

        /* Link to the next region unless this was the last one. */
        let next_region_idx = if j < inst.regions.len() - 1 {
            last_offset
        } else {
            0
        };
        put_u32(buf, rgn_pos + 16, next_region_idx);
    }
}
