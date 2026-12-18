/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `labelmaps_sl.cpp`: code handling saving and loading of rail type label mappings. The
//! saved label lists are the type registry's (`type_registry.rs`); a row is staged in a local
//! `LabelObject` the table addresses.

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{ChunkType, OpenTTDSaveLoadServices, Status, VarTypes, iterate_array, set_array_index};
use crate::newgrf_commons::LabelObject;
use crate::rail::get_rail_type_info;
use crate::rail_type::{RailType, RailTypeLabel};
use crate::road::{get_road_tram_type, get_road_type_info};
use crate::road_type::{RoadType, RoadTypeLabel};
use crate::type_availability;
use crate::type_registry::{
    push_rail_type_label, push_road_type_label, reserve_rail_type_label_list,
    reserve_road_type_label_list, services as type_services,
};
use std::mem::offset_of;

/// Original field order for `_label_object_desc`.
static LABEL_OBJECT_SL_COMPAT: [SaveLoadCompat; 1] = [slc_var(b"label")];

/// `RAILChunkHandler::description`.
static RAIL_DESCRIPTION: [SaveLoad; 1] = [sle_var(
    b"label",
    offset_of!(LabelObject<RailTypeLabel>, label),
    VarTypes::SLE_UINT32,
)];

/// `ROTTChunkHandler::description`.
static ROTT_DESCRIPTION: [SaveLoad; 2] = [
    sle_var(
        b"label",
        offset_of!(LabelObject<RoadTypeLabel>, label),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"subtype",
        offset_of!(LabelObject<RoadTypeLabel>, subtype),
        VarTypes::SLE_UINT8,
    ),
];

/// The `RAIL` chunk.
pub(super) struct RailChunkHandler;

/// The chunk of the rail type labels.
pub(super) static RAIL: RailChunkHandler = RailChunkHandler;

impl RustChunkHandler for RailChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"RAIL")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &RAIL_DESCRIPTION)?;

        let shared = type_services().shared();
        let mut lo = LabelObject {
            label: RailTypeLabel::from_base(0),
            subtype: 0,
        };
        for r in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
            lo.label = get_rail_type_info(shared, r).label();

            set_array_index(u32::from(r.to_underlying()));
            sl_object(services, (&raw mut lo).cast(), &RAIL_DESCRIPTION)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &RAIL_DESCRIPTION, &LABEL_OBJECT_SL_COMPAT)?;

        reserve_rail_type_label_list();

        let mut lo = LabelObject {
            label: RailTypeLabel::from_base(0),
            subtype: 0,
        };

        while iterate_array(services)? != -1 {
            sl_object(services, (&raw mut lo).cast(), &slt)?;
            push_rail_type_label(lo);
        }
        Ok(())
    }
}

/// The `ROTT` chunk.
pub(super) struct RottChunkHandler;

/// The chunk of the road type labels.
pub(super) static ROTT: RottChunkHandler = RottChunkHandler;

impl RustChunkHandler for RottChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ROTT")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ROTT_DESCRIPTION)?;

        let types = type_availability::services(type_services().shared());
        let mut lo = LabelObject {
            label: RoadTypeLabel::from_base(0),
            subtype: 0,
        };
        for r in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
            lo.label = get_road_type_info(types, r).label();
            lo.subtype = u8::from(get_road_tram_type(r).to_underlying());

            set_array_index(u32::from(r.to_underlying()));
            sl_object(services, (&raw mut lo).cast(), &ROTT_DESCRIPTION)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ROTT_DESCRIPTION, &LABEL_OBJECT_SL_COMPAT)?;

        reserve_road_type_label_list();

        let mut lo = LabelObject {
            label: RoadTypeLabel::from_base(0),
            subtype: 0,
        };

        while iterate_array(services)? != -1 {
            sl_object(services, (&raw mut lo).cast(), &slt)?;
            push_road_type_label(lo);
        }
        Ok(())
    }
}
