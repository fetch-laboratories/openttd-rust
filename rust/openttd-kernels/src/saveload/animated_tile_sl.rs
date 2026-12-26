/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `animated_tile_sl.cpp`: code handling saving and loading of animated tiles.
//!
//! The table's vector is a staged copy of `_animated_tiles` (`animated_tile.rs`), a local of
//! the handler that the table addresses. Loading publishes the staged tiles to the queue on
//! every return, a corrupt one included, so the queue holds what the original's in-place
//! writes leave before the facade raises the error.
#![deny(unsafe_code)]

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_vector};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarType, VarTypes, copy_u32, corrupt,
    get_field_length, iterate_array, set_array_index, version_before,
};
use crate::animated_tile::{animated_tile_indices, publish_animated_tiles};

/// `SLEG_VECTOR("tiles", _animated_tiles, SLE_UINT32)`, over the staged copy.
static ANIMATED_TILE_DESC: [SaveLoad; 1] = [sle_vector(b"tiles", 0, VarTypes::SLE_UINT32)];

/// Original field order for `_animated_tile_desc`.
static ANIMATED_TILE_SL_COMPAT: [SaveLoadCompat; 1] = [slc_var(b"tiles")];

/// The `ANIT` chunk.
pub(super) struct AnitChunkHandler;

/// The chunk of the animated tiles.
pub(super) static ANIT: AnitChunkHandler = AnitChunkHandler;

/// `ANITChunkHandler::Load` over the staged `animated_tiles`.
fn load_tiles(services: &OpenTTDSaveLoadServices, animated_tiles: &mut Vec<u32>) -> Status {
    /* Before version 80 we did NOT have a variable length animated tile table */
    if version_before(SaveLoadVersion::SLV_80) {
        /* In pre version 6, we has 16bit per tile, now we have 32bit per tile, convert it ;) */
        let mut anim_list = [0u32; 256];
        let conv = if version_before(SaveLoadVersion::SLV_6) {
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32)
        } else {
            VarTypes::SLE_UINT32
        };
        copy_u32(services, &mut anim_list, VarType::from(conv))?;

        for tile in anim_list {
            if tile == 0 {
                break;
            }
            animated_tiles.push(tile);
        }
        return Ok(());
    }

    if version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) {
        let count = get_field_length() / size_of::<u32>();
        animated_tiles.clear();
        animated_tiles.resize(animated_tiles.len() + count, 0);
        return copy_u32(
            services,
            animated_tiles,
            VarType::from(VarTypes::SLE_UINT32),
        );
    }

    let slt = sl_compat_table_header(services, &ANIMATED_TILE_DESC, &ANIMATED_TILE_SL_COMPAT)?;

    if iterate_array()? == -1 {
        return Ok(());
    }
    sl_object(services, (&raw mut *animated_tiles).cast(), &slt)?;
    if iterate_array()? != -1 {
        return Err(corrupt("Too many ANIT entries"));
    }
    Ok(())
}

impl RustChunkHandler for AnitChunkHandler {
    chunk!(b"ANIT", CH_TABLE);

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut animated_tiles = animated_tile_indices();

        sl_table_header(services, &ANIMATED_TILE_DESC)?;

        set_array_index(0);
        sl_object(
            services,
            (&raw mut animated_tiles).cast(),
            &ANIMATED_TILE_DESC,
        )
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut animated_tiles = animated_tile_indices();
        let result = load_tiles(services, &mut animated_tiles);
        publish_animated_tiles(&animated_tiles);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_TABLE, Loaded, TestCodec, array, field, gamma};
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{ANIT, publish_animated_tiles};
    use crate::animated_tile::animated_tile_indices;

    /// The chunk of the queue 333, 444, 555, after its ID.
    fn chunk() -> Vec<u8> {
        let header = [field(0x06 | 0x10, b"tiles"), vec![0]].concat();
        let tiles = [333_u32, 444, 555].map(u32::to_be_bytes).concat();
        array(CH_TABLE, Some(&header), &[&[gamma(3), tiles].concat()])
    }

    /// An input's name, bytes and version, its error, and the tiles after it.
    type Row<'a> = (
        &'a str,
        Vec<u8>,
        SaveLoadVersion,
        Option<&'a str>,
        &'a [u32],
    );

    /// The outcome of a damaged or old chunk, and the queue it leaves of 11, 22: the values are
    /// those of the original.
    #[test]
    fn a_damaged_chunk_leaves_the_tiles_read_before_the_damage() {
        const CURRENT: SaveLoadVersion = SaveLoadVersion::SAVEGAME_VERSION;
        let valid = chunk();
        let partial = valid[..valid.len() - 5].to_vec();
        let mut excess = valid.clone();
        excess.pop();
        excess.extend([2, 0, 0]);
        let riff = [0, 0, 0, 12, 0, 0, 1, 77, 0, 0, 1, 188];
        let mut fixed = riff.to_vec();
        fixed.resize(1028, 0);
        fixed[2..4].copy_from_slice(&[4, 0]);

        let end = "Unexpected end of chunk";
        let rows: [Row<'_>; 6] = [
            ("valid", valid, CURRENT, None, &[333, 444, 555]),
            (
                "header",
                vec![CH_TABLE, 2, 0xFF],
                CURRENT,
                Some(end),
                &[11, 22],
            ),
            ("partial", partial, CURRENT, Some(end), &[333, 444, 0]),
            (
                "excess",
                excess,
                CURRENT,
                Some("Too many ANIT entries"),
                &[333, 444, 555],
            ),
            (
                "fixed",
                fixed,
                SaveLoadVersion(79),
                None,
                &[11, 22, 333, 444],
            ),
            (
                "riff",
                riff.to_vec(),
                SaveLoadVersion::SLV_80,
                Some(end),
                &[333, 444, 0],
            ),
        ];
        for (name, bytes, version, error, queue) in rows {
            publish_animated_tiles(&[11, 22]);
            let Loaded {
                status,
                error: message,
                ..
            } = TestCodec::new(version).load(&ANIT, &bytes);
            assert_eq!(
                status,
                error.map_or(Ok(()), |_| Err(SL_STATUS_CORRUPT)),
                "{name}"
            );
            assert_eq!(message, error.unwrap_or_default().as_bytes(), "{name}");
            assert_eq!(animated_tile_indices(), queue, "{name}");
        }
    }

    /// On a 32-bit target a length that no vector holds (`0x2000_0000` elements are 2 GiB, past
    /// `isize::MAX` bytes) ends the load without an error message, before any element is read.
    #[cfg(target_pointer_width = "32")]
    #[test]
    fn rust_vector_length_past_its_capacity_ends_the_load() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [field(0x06 | 0x10, b"tiles"), vec![0]].concat();
        let row = gamma(0x2000_0000);
        let loaded = codec.load(&ANIT, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!(loaded.status, Err(super::super::SL_STATUS_EXCEPTION));
        assert_eq!(loaded.error, b"");
        assert_eq!(loaded.unread, 1);
    }
}
