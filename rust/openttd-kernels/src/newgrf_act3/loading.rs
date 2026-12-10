/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action 3 dispatch and ordered sprite bindings. Engine history is process-wide
//! and survives loader resets. No history borrow spans native engine operations.
#![allow(clippy::cast_possible_truncation, clippy::too_many_lines)]
use crate::cargo_type::CargoType;
use crate::debug::grf_msg;
use crate::engine_type::EngineID;
use crate::game_state::GameState;
use crate::industrytype;
use crate::newgrf::{
    CF_END, GSF_AIRCRAFT, GSF_AIRPORTS, GSF_AIRPORTTILES, GSF_BADGES, GSF_CANALS, GSF_CARGOES,
    GSF_DEFAULT, GSF_END, GSF_HOUSES, GSF_INDUSTRIES, GSF_INDUSTRYTILES, GSF_OBJECTS,
    GSF_RAILTYPES, GSF_ROADSTOPS, GSF_ROADTYPES, GSF_ROADVEHICLES, GSF_SHIPS, GSF_STATIONS,
    GSF_TRAINS, GSF_TRAMTYPES,
};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal, Read};
use crate::newgrf_commons::{CargoGRFFileProps, StandardSpriteGroup};
use crate::newgrf_loading::{self as loading, Services};
use crate::newgrf_specs::SpecServices;
use std::ffi::c_void;

/// The native binding operations of Action 3's spec and engine bindings.
#[repr(C)]
pub struct BindingServices {
    pub(crate) badge_bind: unsafe extern "C" fn(*mut c_void, u16, u8, *const c_void) -> bool,
    pub(crate) canal_bind: unsafe extern "C" fn(u8, *const c_void, *const c_void),
    pub(crate) cargo_bind: unsafe extern "C" fn(u8, *const c_void, *const c_void),
    pub(crate) object_spec:
        unsafe extern "C" fn(*mut c_void, u16) -> *mut crate::objects::ObjectSpec,
    pub(crate) rail_bind: unsafe extern "C" fn(u8, u8, *const c_void, *const c_void),
    pub(crate) road_bind: unsafe extern "C" fn(u8, u8, *const c_void, *const c_void),
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGrfBindingServices" ["grf_loading"] => BindingServices { badge_bind, canal_bind, cargo_bind, object_spec, rail_bind, road_bind };
}

static LAST_ENGINES: GameState<Vec<EngineID>> = GameState::new(Vec::new());
unsafe fn resize_last(count: u8) {
    unsafe { &mut *LAST_ENGINES.get() }.resize(usize::from(count), EngineID(0));
}
unsafe fn remember_last(index: usize, engine: EngineID) {
    unsafe {
        (&mut *LAST_ENGINES.get())[index] = engine;
    }
}
unsafe fn group(id: u16) -> *const c_void {
    unsafe { (*loading::cur_gps()).spritegroups[usize::from(id)].cast() }
}
unsafe fn valid_group(id: u16, function: &str) -> bool {
    if u32::from(id) > crate::newgrf_internal::MAX_SPRITEGROUP || unsafe { group(id) }.is_null() {
        grf_msg!(
            1,
            "{function}: Spritegroup 0x{id:04X} out of range or empty, skipping."
        );
        false
    } else {
        true
    }
}
unsafe fn vehicle_map(
    s: &Services,
    buf: &mut ByteReader,
    feature: u8,
    mut count: u8,
) -> Result<(), OTTDByteReaderSignal> {
    unsafe {
        let override_wagon = count & 0x80 != 0;
        if override_wagon {
            count &= 0x7f;
            let size = (&*LAST_ENGINES.get()).len();
            if size == 0 {
                grf_msg!(
                    0,
                    "VehicleMapSpriteGroup: WagonOverride: No engine to do override with"
                );
                return Ok(());
            }
            grf_msg!(
                6,
                "VehicleMapSpriteGroup: WagonOverride: {size} engines, {count} wagons"
            );
        } else {
            resize_last(count);
        }
        let file = (*loading::cur_gps()).grffile.cast::<c_void>();
        let mut engines = Vec::with_capacity(usize::from(count));
        for i in 0..count {
            let local = buf.read_extended_byte()?;
            let Some(e) = crate::engine_loading::get_new_engine(
                &*s.engine,
                crate::newgrf::GRFFileRef::of((*s.engine).shared(), file.cast()),
                crate::vehicle_type::VehicleType(feature),
                local,
                false,
            ) else {
                loading::disable_grf(s, crate::table::strings::STR_NEWGRF_ERROR_INVALID_ID, None);
                return Ok(());
            };
            let engine = e.as_ptr();
            let id = crate::engine_capabilities::index((*s.engine).capabilities, e);
            engines.push((id, engine));
            if !override_wagon {
                remember_last(usize::from(i), id);
            }
        }
        let cargos = buf.read_byte()?;
        for cargo_index in 0..cargos {
            let cargo = buf.read_byte()?;
            let id = buf.read_word()?;
            if !valid_group(id, "VehicleMapSpriteGroup") {
                continue;
            }
            grf_msg!(
                8,
                "VehicleMapSpriteGroup: * [{cargo_index}] Cargo type 0x{cargo:X}, group id 0x{id:02X}"
            );
            let cargo = super::translate_cargo(feature, cargo, file);
            if !crate::cargo_type::is_valid_cargo_type(CargoType(cargo)) {
                continue;
            }
            for (i, (engine, record)) in engines.iter().enumerate() {
                grf_msg!(7, "VehicleMapSpriteGroup: [{i}] Engine {}...", engine.0);
                if override_wagon {
                    let last = (&*LAST_ENGINES.get()).clone();
                    crate::engine::bindings::set_wagon_override_sprites(
                        crate::vehicle::EngineRef::of(*record),
                        crate::cargo_type::CargoType(cargo),
                        group(id).cast(),
                        &last,
                    );
                } else {
                    crate::engine::bindings::set_custom_engine_sprites(
                        crate::vehicle::EngineRef::of(*record),
                        *engine,
                        crate::cargo_type::CargoType(cargo),
                        group(id).cast(),
                    );
                }
            }
        }
        let id = buf.read_word()?;
        if !valid_group(id, "VehicleMapSpriteGroup") {
            return Ok(());
        }
        grf_msg!(8, "-- Default group id 0x{id:04X}");
        for (engine, record) in engines {
            if override_wagon {
                let last = (&*LAST_ENGINES.get()).clone();
                crate::engine::bindings::set_wagon_override_sprites(
                    crate::vehicle::EngineRef::of(record),
                    CargoGRFFileProps::SG_DEFAULT,
                    group(id).cast(),
                    &last,
                );
            } else {
                crate::engine::bindings::set_custom_engine_sprites(
                    crate::vehicle::EngineRef::of(record),
                    engine,
                    CargoGRFFileProps::SG_DEFAULT,
                    group(id).cast(),
                );
                crate::engine::bindings::set_engine_grf(
                    s.shared(),
                    crate::vehicle::EngineRef::of(record),
                    file.cast(),
                );
            }
        }
        Ok(())
    }
}
fn bind_standard<S, T>(
    table: &SpecServices<S, T>,
    spec: *mut S,
    local: u16,
    cargo: Option<u8>,
    group: *const c_void,
) {
    if spec.is_null() {
        grf_msg!(1, "MapSpriteGroup: {local} undefined, skipping.");
    } else if cargo.is_some() {
        (table.standard().set_sprite_group)(spec, StandardSpriteGroup::Purchase.0 as u8, group);
    } else {
        (table.standard().set_sprite_group)(spec, StandardSpriteGroup::Default.0 as u8, group);
        (table.set_grf_file)(spec, unsafe { (*loading::cur_gps()).grffile }.cast());
        (table.set_local_id)(spec, local);
    }
}
/// `bind_standard` for a Rust-owned record's `SubstituteGRFFileProps`.
unsafe fn bind_record(
    props: Option<*mut industrytype::SubstituteProps>,
    local: u16,
    cargo: Option<u8>,
    group: *const c_void,
    shared: &crate::services::Services,
) {
    let Some(props) = props else {
        grf_msg!(1, "MapSpriteGroup: {local} undefined, skipping.");
        return;
    };
    unsafe {
        if cargo.is_some() {
            (*props).spritegroups[StandardSpriteGroup::Purchase.0 as usize] = group;
        } else {
            (*props).spritegroups[StandardSpriteGroup::Default.0 as usize] = group;
            // GRFFilePropsBase::SetGRFFile.
            let file = (*loading::cur_gps()).grffile.cast::<c_void>();
            (*props).grffile = file;
            (*props).grfid = if file.is_null() {
                0
            } else {
                (shared.grf_file_id)(file)
            };
            (*props).local_id = local;
        }
    }
}
unsafe fn map_binding(
    s: &Services,
    feature: u8,
    local: u16,
    cargo: Option<u8>,
    group: *const c_void,
) {
    unsafe {
        let file = (*loading::cur_gps()).grffile.cast::<c_void>();
        let bindings = &*s.bindings;
        let specs = s.shared().specs();
        if matches!(
            feature,
            GSF_HOUSES
                | GSF_INDUSTRIES
                | GSF_INDUSTRYTILES
                | GSF_AIRPORTS
                | GSF_AIRPORTTILES
                | GSF_OBJECTS
        ) && cargo.is_some_and(|c| c != 0xff)
        {
            grf_msg!(
                1,
                "MapSpriteGroup: Invalid cargo bitnum {}, skipping.",
                cargo.unwrap()
            );
            return;
        }
        match feature {
            GSF_HOUSES => {
                let grffile = crate::newgrf::GRFFileRef::of(s.shared(), file.cast());
                let spec = if usize::from(local) >= grffile.housespec_size() {
                    std::ptr::null_mut()
                } else {
                    grffile.housespec_get(usize::from(local))
                };
                bind_standard(specs.house(), spec, local, cargo, group);
            }
            GSF_INDUSTRIES => {
                let specs = industrytype::file_specs(file.cast());
                let spec = specs.industries.get_mut(usize::from(local));
                let props = spec
                    .and_then(|spec| spec.as_deref_mut())
                    .map(|spec| &raw mut spec.grf_prop);
                bind_record(props, local, cargo, group, s.shared());
            }
            GSF_INDUSTRYTILES => {
                let specs = industrytype::file_specs(file.cast());
                let spec = specs.tiles.get_mut(usize::from(local));
                let props = spec
                    .and_then(|spec| spec.as_deref_mut())
                    .map(|spec| &raw mut spec.grf_prop);
                bind_record(props, local, cargo, group, s.shared());
            }
            GSF_AIRPORTS => {
                let grffile = crate::newgrf::GRFFileRef::of(s.shared(), file.cast());
                let spec = if usize::from(local) >= grffile.airportspec_size() {
                    std::ptr::null_mut()
                } else {
                    grffile.airportspec_get(usize::from(local))
                };
                bind_standard(specs.airport(), spec, local, cargo, group);
            }
            GSF_AIRPORTTILES => {
                let grffile = crate::newgrf::GRFFileRef::of(s.shared(), file.cast());
                let spec = if usize::from(local) >= grffile.airtspec_size() {
                    std::ptr::null_mut()
                } else {
                    grffile.airtspec_get(usize::from(local))
                };
                bind_standard(specs.airport_tile(), spec, local, cargo, group);
            }
            GSF_OBJECTS => bind_standard(
                specs.object(),
                (bindings.object_spec)(file, local),
                local,
                cargo,
                group,
            ),
            GSF_STATIONS => {
                let grffile = crate::newgrf::GRFFileRef::of((*s.stations).shared(), file.cast());
                if let Some(cargo) = cargo {
                    crate::station_definitions::station_map_specific(
                        s.stations, grffile, local, cargo, group,
                    );
                } else {
                    crate::station_definitions::station_map_default(
                        s.stations, grffile, local, group,
                    );
                }
            }
            GSF_ROADSTOPS => {
                let grffile = crate::newgrf::GRFFileRef::of((*s.stations).shared(), file.cast());
                if let Some(cargo) = cargo {
                    crate::station_definitions::roadstop_map_specific(
                        s.stations, grffile, local, cargo, group,
                    );
                } else {
                    crate::station_definitions::roadstop_map_default(
                        s.stations, grffile, local, group,
                    );
                }
            }
            GSF_CANALS => {
                if cargo.is_none() {
                    if local >= CF_END {
                        grf_msg!(
                            1,
                            "CanalMapSpriteGroup: Canal subset {local} out of range, skipping"
                        );
                    } else {
                        (bindings.canal_bind)(local as u8, file, group);
                    }
                }
            }
            GSF_CARGOES => {
                if cargo.is_none() {
                    if local >= u16::from(crate::cargo_type::CargoType::NUM_CARGO.0) {
                        grf_msg!(
                            1,
                            "CargoMapSpriteGroup: Cargo type {local} out of range, skipping"
                        );
                    } else {
                        (bindings.cargo_bind)(local as u8, file, group);
                    }
                }
            }
            GSF_RAILTYPES => {
                if let Some(cargo) = cargo {
                    if cargo >= crate::rail::RTSG_END {
                        return;
                    }
                    let map = crate::newgrf::GRFFileRef::of(s.shared(), file.cast()).railtype_map();
                    let railtype = if usize::from(local) < map.size() {
                        map.at(usize::from(local)).0
                    } else {
                        crate::rail_type::RailType::INVALID_RAILTYPE.0
                    };
                    if crate::rail_type::RailType(railtype)
                        != crate::rail_type::RailType::INVALID_RAILTYPE
                    {
                        (bindings.rail_bind)(railtype, cargo, file, group);
                    }
                }
            }
            GSF_ROADTYPES | GSF_TRAMTYPES => {
                if let Some(cargo) = cargo {
                    if cargo >= crate::road::ROTSG_END {
                        return;
                    }
                    let grffile = crate::newgrf::GRFFileRef::of(s.shared(), file.cast());
                    let map = if feature == GSF_TRAMTYPES {
                        grffile.tramtype_map()
                    } else {
                        grffile.roadtype_map()
                    };
                    let roadtype = if usize::from(local) < map.size() {
                        map.at(usize::from(local)).0
                    } else {
                        crate::road_type::RoadType::INVALID_ROADTYPE.0
                    };
                    if crate::road_type::RoadType(roadtype)
                        != crate::road_type::RoadType::INVALID_ROADTYPE
                    {
                        (bindings.road_bind)(roadtype, cargo, file, group);
                    }
                }
            }
            GSF_BADGES => {
                if cargo.is_some_and(|c| c >= GSF_END) {
                    return;
                }
                if !(bindings.badge_bind)(file, local, cargo.unwrap_or(GSF_DEFAULT), group) {
                    grf_msg!(1, "BadgeMapSpriteGroup: Badge {local} undefined, skipping");
                }
            }
            _ => unreachable!(),
        }
    }
}
unsafe fn map_sprite_group(
    s: &Services,
    buf: &mut ByteReader,
    feature: u8,
    count: u8,
) -> Result<(), OTTDByteReaderSignal> {
    unsafe {
        let mut ids = [0; 256];
        for id in &mut ids[..usize::from(count)] {
            *id = buf.read_extended_byte()?;
        }
        let ids = &ids[..usize::from(count)];
        let cargos = buf.read_byte()?;
        for _ in 0..cargos {
            let cargo = buf.read_byte()?;
            let id = buf.read_word()?;
            if !valid_group(id, "MapSpriteGroup") {
                continue;
            }
            for &local in ids {
                map_binding(s, feature, local, Some(cargo), group(id));
            }
        }
        let id = buf.read_word()?;
        if valid_group(id, "MapSpriteGroup") {
            for &local in ids {
                map_binding(s, feature, local, None, group(id));
            }
        }
        Ok(())
    }
}
pub(crate) unsafe fn feature_map_sprite_group(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    unsafe {
        let feature = buf.read_byte()?;
        let count = buf.read_byte()?;
        if feature >= GSF_END {
            grf_msg!(
                1,
                "FeatureMapSpriteGroup: Unsupported feature 0x{feature:02X}, skipping"
            );
            return Ok(());
        }
        if count == 0 {
            buf.read_byte()?;
            let id = buf.read_word()?;
            if !valid_group(id, "FeatureMapSpriteGroup") {
                return Ok(());
            }
            grf_msg!(
                6,
                "FeatureMapSpriteGroup: Adding generic feature callback for feature 0x{feature:02X}"
            );
            crate::newgrf_generic::add_generic_callback(
                crate::newgrf::GrfSpecFeature(feature),
                (*loading::cur_gps()).grffile.cast(),
                group(id),
            );
            return Ok(());
        }
        loading::cur_grffile(s).grf_features_set(crate::newgrf::GrfSpecFeature(feature));
        grf_msg!(
            6,
            "FeatureMapSpriteGroup: Feature 0x{feature:02X}, {count} ids"
        );
        match feature {
            GSF_TRAINS | GSF_ROADVEHICLES | GSF_SHIPS | GSF_AIRCRAFT => {
                vehicle_map(s, buf, feature, count)
            }
            GSF_CANALS | GSF_STATIONS | GSF_HOUSES | GSF_INDUSTRIES | GSF_INDUSTRYTILES
            | GSF_CARGOES | GSF_AIRPORTS | GSF_OBJECTS | GSF_RAILTYPES | GSF_ROADTYPES
            | GSF_TRAMTYPES | GSF_AIRPORTTILES | GSF_ROADSTOPS | GSF_BADGES => {
                map_sprite_group(s, buf, feature, count)
            }
            _ => {
                grf_msg!(
                    1,
                    "FeatureMapSpriteGroup: Unsupported feature 0x{feature:02X}, skipping"
                );
                Ok(())
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_engines_serialized_threads_and_resize() {
        unsafe {
            resize_last(0);
        }
        std::thread::spawn(|| unsafe {
            resize_last(2);
            remember_last(0, EngineID(42));
            remember_last(1, EngineID(99));
        })
        .join()
        .unwrap();
        std::thread::spawn(|| unsafe {
            resize_last(3);
            assert_eq!(
                &*LAST_ENGINES.get(),
                &[EngineID(42), EngineID(99), EngineID(0)]
            );
            resize_last(1);
            resize_last(2);
            assert_eq!(&*LAST_ENGINES.get(), &[EngineID(42), EngineID(0)]);
        })
        .join()
        .unwrap();
        unsafe {
            resize_last(0);
        }
    }
}
