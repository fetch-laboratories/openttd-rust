/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `object_sl.cpp`: code handling saving and loading of objects. The rows are the object
//! pool's records (`object_base.rs`), which the table addresses in place; a record is reached
//! by reference only between codec calls, never across one.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_ref, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::newgrf_sl::NewGRFMappingChunkHandler;
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    iterate_array, set_array_index, shared_services, version_before,
};
use crate::map_func::World;
use crate::object_base::{OBJECT_POOL, Object, iterate_objects};
use crate::object_type::ObjectID;
use crate::override_manager::object_mngr;
use crate::tile_type::TileType;
use std::mem::offset_of;

/// The object mapping chunk.
pub(super) static OBID: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"OBID",
    mapping: object_mngr,
};

/// `_object_desc`.
static OBJECT_DESC: [SaveLoad; 8] = [
    sle_var(
        b"location.tile",
        offset_of!(Object, location.tile),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"location.w",
        offset_of!(Object, location.w),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
    ),
    sle_var(
        b"location.h",
        offset_of!(Object, location.h),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
    ),
    sle_ref(b"town", offset_of!(Object, town), SLRefType::REF_TOWN),
    sle_var(
        b"build_date",
        offset_of!(Object, build_date),
        VarTypes::SLE_UINT32,
    ),
    sle_condvar(
        b"colour",
        offset_of!(Object, colour),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_148,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"view",
        offset_of!(Object, view),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_155,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"type",
        offset_of!(Object, r#type),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_186,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_object_desc`.
static OBJECT_SL_COMPAT: [SaveLoadCompat; 8] = [
    slc_var(b"location.tile"),
    slc_var(b"location.w"),
    slc_var(b"location.h"),
    slc_var(b"town"),
    slc_var(b"build_date"),
    slc_var(b"colour"),
    slc_var(b"view"),
    slc_var(b"type"),
];

/// `OBJSChunkHandler`.
pub(super) struct ObjsChunkHandler;

/// The chunk of the objects.
pub(super) static OBJS: ObjsChunkHandler = ObjsChunkHandler;

impl RustChunkHandler for ObjsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"OBJS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &OBJECT_DESC)?;

        /* Write the objects */
        for o in iterate_objects() {
            set_array_index(o.index().base());
            sl_object(services, o.0.cast(), &OBJECT_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "ObjectID(index) converts the int to uint32_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &OBJECT_DESC, &OBJECT_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let o = OBJECT_POOL
                .allocate_at(ObjectID::from_base(index as u32), Object::new)
                .map_err(corrupt)?;
            sl_object(services, o.cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        // The map descriptor holds for the whole pass: nothing below allocates a map.
        let map = std::cell::OnceCell::new();
        for o in iterate_objects() {
            sl_object(services, o.0.cast(), &OBJECT_DESC)?;
            if version_before(SaveLoadVersion::SLV_148)
                && !map
                    .get_or_init(|| World::new(shared_services(services)))
                    .is_tile_type(o.location_tile(), TileType::MP_OBJECT)
            {
                /* Due to a small bug stale objects could remain. */
                o.delete();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
