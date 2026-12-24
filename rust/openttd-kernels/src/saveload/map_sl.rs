/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `map_sl.cpp` and `compat/map_sl_compat.h`: code handling saving and loading of map.
//!
//! `MAPS` holds the dimensions, and each further chunk one member of every tile, which
//! [`TileField`] names. A tile chunk goes through a stack buffer of [`MAP_SL_BUF_SIZE`] tiles
//! that reaches the map only once it is read, so a load that fails leaves exactly the batches
//! before the failing one written. No callback of the codec replaces the map, so one
//! [`World`] serves a chunk.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sleg_condvar};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadVersion, Status,
    VarType, VarTypes, copy_u8, copy_u16, corrupt, iterate_array, set_array_index, set_length,
    shared_services, version_before,
};
use crate::bitmath_func::gb_u8;
use crate::game_state::GameState;
use crate::map_func::{Map, TileFields, TileTypeAccess, World};
use crate::tile_type::TileIndex;
use std::marker::PhantomData;

/// `_map_dim_x`, which keeps its value between saves and loads.
static MAP_DIM_X: GameState<u32> = GameState::new(0);
/// `_map_dim_y`, which keeps its value between saves and loads.
static MAP_DIM_Y: GameState<u32> = GameState::new(0);

/// `_map_desc`.
fn map_desc() -> [SaveLoad; 2] {
    [
        sleg_condvar(
            b"dim_x",
            MAP_DIM_X.get().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"dim_y",
            MAP_DIM_Y.get().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_map_desc`.
static MAP_SL_COMPAT: [SaveLoadCompat; 2] = [slc_var(b"dim_x"), slc_var(b"dim_y")];

/// `_map_dim_x` and `_map_dim_y`.
#[expect(unsafe_code, reason = "loads of this module's two statics")]
fn map_dim() -> (u32, u32) {
    // SAFETY: Save and load hold the game-state mutex, and no borrow of either is live.
    unsafe { (*MAP_DIM_X.get(), *MAP_DIM_Y.get()) }
}

/// The body `MAPSChunkHandler::Load` and `LoadCheck` share: read the one row into `_map_dim_x`
/// and `_map_dim_y`. False without a row, where both return.
fn load_dimensions(services: &OpenTTDSaveLoadServices) -> Result<bool, OpenTTDRustSaveLoadStatus> {
    let slt = sl_compat_table_header(services, &map_desc(), &MAP_SL_COMPAT)?;

    if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
        return Ok(false);
    }
    sl_object(services, std::ptr::null_mut(), &slt)?;
    if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
        return Err(corrupt("Too many MAPS entries"));
    }
    Ok(true)
}

/// The `MAPS` chunk.
pub(super) struct MapsChunkHandler;

/// The chunk of the map's dimensions.
pub(super) static MAPS: MapsChunkHandler = MapsChunkHandler;

impl RustChunkHandler for MapsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"MAPS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "stores to this module's two statics")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let map_desc = map_desc();
        sl_table_header(services, &map_desc)?;

        let w = World::new(shared_services(services));
        // SAFETY: Save and load hold the game-state mutex, and no borrow of either is live.
        unsafe {
            *MAP_DIM_X.get() = w.dimensions.size_x();
            *MAP_DIM_Y.get() = w.size_y();
        }

        set_array_index(0);
        sl_object(services, std::ptr::null_mut(), &map_desc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        if load_dimensions(services)? {
            let (map_dim_x, map_dim_y) = map_dim();
            crate::map::allocate(shared_services(services), map_dim_x, map_dim_y);
        }
        Ok(())
    }

    #[expect(
        unsafe_code,
        reason = "stores to the two previewed sizes the services table names"
    )]
    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        if load_dimensions(services)? {
            let (map_dim_x, map_dim_y) = map_dim();
            // SAFETY: `saveload.cpp` fills the table with the addresses of two members of
            // `_load_check_data`, which lives for the process.
            unsafe {
                services.load_check_map_size_x.write(map_dim_x);
                services.load_check_map_size_y.write(map_dim_y);
            }
        }
        Ok(())
    }
}

/// `MAP_SL_BUF_SIZE`.
const MAP_SL_BUF_SIZE: usize = 4096;

/// The type of a tile's member, `uint8_t` or `uint16_t`.
pub(super) trait TileValue: Copy + Default {
    /// The conversion of a member saved as it is held.
    const CONV: VarTypes;
    /// `SlCopy(buf.data(), buf.size(), conv)`.
    fn sl_copy(services: &OpenTTDSaveLoadServices, buf: &mut [Self], conv: VarType) -> Status;
}
impl TileValue for u8 {
    const CONV: VarTypes = VarTypes::SLE_UINT8;
    fn sl_copy(services: &OpenTTDSaveLoadServices, buf: &mut [Self], conv: VarType) -> Status {
        copy_u8(services, buf, conv)
    }
}
impl TileValue for u16 {
    const CONV: VarTypes = VarTypes::SLE_UINT16;
    fn sl_copy(services: &OpenTTDSaveLoadServices, buf: &mut [Self], conv: VarType) -> Status {
        copy_u16(services, buf, conv)
    }
}

/// The member of a tile that one chunk holds.
pub(super) trait TileField: Sync {
    /// The member's type.
    type Value: TileValue;
    /// The chunk's ID.
    const ID: [u8; 4];
    /// The member's value.
    fn get(fields: &TileFields<'_>) -> Self::Value;
    /// Set the member of `tile`.
    fn set(tiles: &TileTypeAccess, tile: TileIndex, value: Self::Value) -> Option<()>;
    /// The conversion a load of the file's version makes.
    fn load_conv() -> VarTypes {
        Self::Value::CONV
    }
}

/// A `CH_RIFF` chunk of one member of every tile.
pub(super) struct TileChunkHandler<F>(PhantomData<F>);

/// Load the member `F` of every tile.
fn load_tiles<F: TileField>(services: &OpenTTDSaveLoadServices) -> Status {
    let w = World::new(shared_services(services));
    let mut buf = [F::Value::default(); MAP_SL_BUF_SIZE];

    for first in Map::iterate(w.types.count()).step_by(MAP_SL_BUF_SIZE) {
        F::Value::sl_copy(services, &mut buf, VarType::from(F::load_conv()))?;
        for (i, &value) in (first.base()..).zip(&buf) {
            let _ = F::set(&w.types, TileIndex::from_base(i), value);
        }
    }
    Ok(())
}

/// Save the member `F` of every tile.
fn save_tiles<F: TileField>(services: &OpenTTDSaveLoadServices) -> Status {
    let w = World::new(shared_services(services));
    let size = w.types.count();
    let mut buf = [F::Value::default(); MAP_SL_BUF_SIZE];

    set_length(services, size as usize * size_of::<F::Value>());
    for first in Map::iterate(size).step_by(MAP_SL_BUF_SIZE) {
        for (i, value) in (first.base()..).zip(&mut buf) {
            let fields = w.types.fields(TileIndex::from_base(i));
            *value = F::get(&fields.expect("live map scalar"));
        }
        F::Value::sl_copy(services, &mut buf, VarType::from(F::Value::CONV))?;
    }
    Ok(())
}

impl<F: TileField> RustChunkHandler for TileChunkHandler<F> {
    fn id(&self) -> u32 {
        u32::from_be_bytes(F::ID)
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_RIFF
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        load_tiles::<F>(services)
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        save_tiles::<F>(services)
    }
}

/// The marker `$marker` of the member the chunk `$id` holds.
macro_rules! tile_field {
    ($(#[$meta:meta])* $marker:ident: $id:literal, $field:ident, $set:ident: $value:ty $(, $load_conv:item)?) => {
        $(#[$meta])*
        pub(super) struct $marker;
        impl TileField for $marker {
            type Value = $value;
            const ID: [u8; 4] = *$id;
            #[inline]
            fn get(fields: &TileFields<'_>) -> $value {
                fields.$field()
            }
            #[inline]
            fn set(tiles: &TileTypeAccess, tile: TileIndex, value: $value) -> Option<()> {
                tiles.$set(tile, value)
            }
            $($load_conv)?
        }
    };
}
tile_field!(/// `MAPTChunkHandler`'s `Tile::type`.
    Type: b"MAPT", r#type, set_kind: u8);
tile_field!(/// `MAPHChunkHandler`'s `Tile::height`.
    Height: b"MAPH", height, set_height: u8);
tile_field!(/// `MAPOChunkHandler`'s `Tile::m1`.
    M1: b"MAPO", m1, set_m1: u8);
tile_field!(/// `MAP2ChunkHandler`'s `Tile::m2`.
M2: b"MAP2", m2, set_m2: u16, fn load_conv() -> VarTypes {
    /* In those versions the m2 was 8 bits */
    if version_before(SaveLoadVersion::SLV_5) {
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16)
    } else {
        VarTypes::SLE_UINT16
    }
});
tile_field!(/// `M3LOChunkHandler`'s `Tile::m3`.
    M3: b"M3LO", m3, set_m3: u8);
tile_field!(/// `M3HIChunkHandler`'s `Tile::m4`.
    M4: b"M3HI", m4, set_m4: u8);
tile_field!(/// `MAP5ChunkHandler`'s `Tile::m5`.
    M5: b"MAP5", m5, set_m5: u8);
tile_field!(/// `MAPEChunkHandler`'s `Tile::m6`.
    M6: b"MAPE", m6, set_m6: u8);
tile_field!(/// `MAP7ChunkHandler`'s `Tile::m7`.
    M7: b"MAP7", m7, set_m7: u8);
tile_field!(/// `MAP8ChunkHandler`'s `Tile::m8`.
    M8: b"MAP8", m8, set_m8: u16);

/// The `MAPE` chunk, whose old form packs four tiles into a byte.
pub(super) struct MapeChunkHandler;

impl RustChunkHandler for MapeChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(M6::ID)
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_RIFF
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        if !version_before(SaveLoadVersion::SLV_42) {
            return load_tiles::<M6>(services);
        }

        let w = World::new(shared_services(services));
        /* 1024, otherwise we overflow on 64x64 maps! */
        let mut buf = [0u8; 1024];
        let mut tiles = Map::iterate(w.types.count());
        while tiles.len() != 0 {
            copy_u8(services, &mut buf, VarType::from(VarTypes::SLE_UINT8))?;
            for byte in buf {
                for start in [0, 2, 4, 6] {
                    if let Some(tile) = tiles.next() {
                        let _ = w.types.set_m6(tile, gb_u8(byte, start, 2));
                    }
                }
            }
        }
        Ok(())
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        save_tiles::<M6>(services)
    }
}

/// The chunk of the tiles' types.
pub(super) static MAPT: TileChunkHandler<Type> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' heights.
pub(super) static MAPH: TileChunkHandler<Height> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' owners.
pub(super) static MAPO: TileChunkHandler<M1> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m2`.
pub(super) static MAP2: TileChunkHandler<M2> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m3`.
pub(super) static M3LO: TileChunkHandler<M3> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m4`.
pub(super) static M3HI: TileChunkHandler<M4> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m5`.
pub(super) static MAP5: TileChunkHandler<M5> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m6`.
pub(super) static MAPE: MapeChunkHandler = MapeChunkHandler;
/// The chunk of the tiles' `m7`.
pub(super) static MAP7: TileChunkHandler<M7> = TileChunkHandler(PhantomData);
/// The chunk of the tiles' `m8`.
pub(super) static MAP8: TileChunkHandler<M8> = TileChunkHandler(PhantomData);

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_TABLE, FILE_U32, TestCodec, array, field, riff};
    use super::super::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{MAP_SL_BUF_SIZE, MAP2, MAPS};
    use crate::map_func::fixture::TestMap;
    use crate::tile_type::TileIndex;

    /// `MAPS` for the game preview: both sizes reach the preview and the map stays as it was; a
    /// second row is one too many.
    #[test]
    fn maps_preview_reports_both_sizes_and_one_row() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [
            field(FILE_U32, b"dim_x"),
            field(FILE_U32, b"dim_y"),
            vec![0],
        ]
        .concat();
        let row = [256u32.to_be_bytes(), 1024u32.to_be_bytes()].concat();
        let (mut size_x, mut size_y) = (0, 0);
        let services = OpenTTDSaveLoadServices {
            load_check_map_size_x: &raw mut size_x,
            load_check_map_size_y: &raw mut size_y,
            ..codec.services()
        };

        let one = array(CH_TABLE, Some(&header), &[&row]);
        let loaded = TestCodec::load_check_with(&services, &MAPS, &one);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        assert_eq!((size_x, size_y), (256, 1024));
        assert!(crate::water_regions::openttd_rust_water_regions().is_null());

        let two = array(CH_TABLE, Some(&header), &[&row, &row]);
        let loaded = TestCodec::load_check_with(&services, &MAPS, &two);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many MAPS entries");
    }

    /// A tile chunk that ends inside its second batch leaves the first batch written and the
    /// second as it was.
    #[test]
    fn failed_batch_leaves_the_batches_before_it() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let mut map = TestMap::new(7, 6);
        let batch = MAP_SL_BUF_SIZE as u32;
        for tile in 0..2 * batch {
            map.set_m2(TileIndex::from_base(tile), 0xAAAA);
        }
        let services = OpenTTDSaveLoadServices {
            shared: map.shared(),
            ..codec.services()
        };
        let mut bytes = riff(&[0x12, 0x34].repeat(MAP_SL_BUF_SIZE + 8));
        bytes.pop();

        let loaded = TestCodec::load_with(&services, &MAP2, &bytes);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        let m2 = |tile| map.with_world(|w| w.types.m2(TileIndex::from_base(tile)));
        assert!((0..batch).all(|tile| m2(tile) == Some(0x1234)));
        assert!((batch..2 * batch).all(|tile| m2(tile) == Some(0xAAAA)));
    }
}
