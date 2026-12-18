/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `water_regions_sl.cpp`: handles saving and loading of water region data.

use super::chunks::RustChunkHandler;
use super::header::skip_table_header;
use super::{ChunkType, OpenTTDSaveLoadServices, Status, skip_array};

/// Water Region savegame data is no longer used, but still needed for old savegames to load
/// without errors.
pub(super) struct WaterRegionChunkHandler;

/// The chunk of the water regions.
pub(super) static WRGN: WaterRegionChunkHandler = WaterRegionChunkHandler;

impl RustChunkHandler for WaterRegionChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"WRGN")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        skip_table_header(services)?;
        skip_array(services)
    }
}

#[cfg(test)]
mod tests {
    use super::super::SaveLoadVersion;
    use super::super::test_codec::{CH_TABLE, FILE_U8, FILE_U16, TestCodec, array, field};
    use super::WRGN;

    /// The water region chunk reads its header and skips its rows, stopping at the chunk's
    /// last byte.
    #[test]
    fn water_regions_are_skipped() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [field(FILE_U8, b"a"), field(FILE_U16, b"b"), vec![0]].concat();
        let mut bytes = array(CH_TABLE, Some(&header), &[&[1, 0, 2], &[3, 0, 4]]);
        bytes.push(0xFF);
        let loaded = codec.load(&WRGN, &bytes);
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 1);
    }
}
