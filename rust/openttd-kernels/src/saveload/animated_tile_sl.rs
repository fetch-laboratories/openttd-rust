/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `animated_tile_sl.cpp`: code handling saving and loading of animated tiles.
//!
//! The table's vector is a staged copy of `_animated_tiles` (`animated_tile.rs`), a local of
//! the handler that the table addresses. Loading publishes the staged tiles to the queue on
//! every return, a corrupt one included, so the queue holds what the original's in-place
//! writes leave before the facade raises the error.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_vector};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarType, VarTypes, copy_u32,
    corrupt, get_field_length, iterate_array, set_array_index, version_before,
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
            &mut animated_tiles[..],
            VarType::from(VarTypes::SLE_UINT32),
        );
    }

    let slt = sl_compat_table_header(services, &ANIMATED_TILE_DESC, &ANIMATED_TILE_SL_COMPAT)?;

    if iterate_array(services)? == -1 {
        return Ok(());
    }
    sl_object(services, (&raw mut *animated_tiles).cast(), &slt)?;
    if iterate_array(services)? != -1 {
        return Err(corrupt("Too many ANIT entries"));
    }
    Ok(())
}

impl RustChunkHandler for AnitChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ANIT")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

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
    use super::super::test_codec::{CH_TABLE, TestCodec, array, field, gamma};
    use super::super::{OpenTTDSaveLoadServices, SL_STATUS_NATIVE, SaveLoadVersion};
    use super::ANIT;
    use std::sync::Mutex;

    /// The lengths the native capacity checks were asked about.
    static CHECKED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

    /// A vector capacity check that throws, as `reserve` does past `max_size()`.
    extern "C" fn too_long(element_size: usize, length: usize) -> bool {
        CHECKED.lock().unwrap().push((element_size, length));
        false
    }

    /// A Rust table's vector asks the native `std::vector::reserve` check for its length
    /// before it reserves, and a length it refuses fails the load with the native status,
    /// before any element is read.
    #[test]
    fn rust_vector_length_goes_through_the_native_capacity_check() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = OpenTTDSaveLoadServices {
            vector_length_check: too_long,
            ..codec.services()
        };
        let header = [field(0x06 | 0x10, b"tiles"), vec![0]].concat();
        let row = gamma(0x3FFF);
        CHECKED.lock().unwrap().clear();
        let loaded =
            TestCodec::load_with(&services, &ANIT, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!(loaded.status, Err(SL_STATUS_NATIVE));
        assert_eq!(*CHECKED.lock().unwrap(), [(4, 0x3FFF)]);
        assert_eq!(loaded.unread, 1);
    }

    /// A vector check that allows every length but the largest, which the native
    /// `std::vector::reserve` refuses.
    #[cfg(target_pointer_width = "32")]
    extern "C" fn allows_all_but_max(element_size: usize, length: usize) -> bool {
        CHECKED.lock().unwrap().push((element_size, length));
        length != usize::MAX
    }

    /// On a 32-bit target a length the native check allows but a `Vec<u32>` cannot hold
    /// (`0x2000_0000` elements are 2 GiB, past `isize::MAX` bytes) fails through the native
    /// check's throw, as the original's allocation throws, before any allocation or read.
    #[cfg(target_pointer_width = "32")]
    #[test]
    fn rust_vector_length_past_its_capacity_fails_through_the_native_throw() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = OpenTTDSaveLoadServices {
            vector_length_check: allows_all_but_max,
            ..codec.services()
        };
        let header = [field(0x06 | 0x10, b"tiles"), vec![0]].concat();
        let row = gamma(0x2000_0000);
        CHECKED.lock().unwrap().clear();
        let loaded =
            TestCodec::load_with(&services, &ANIT, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!(loaded.status, Err(SL_STATUS_NATIVE));
        assert_eq!(
            *CHECKED.lock().unwrap(),
            [(4, 0x2000_0000), (4, usize::MAX)]
        );
        assert_eq!(loaded.unread, 1);
    }
}
