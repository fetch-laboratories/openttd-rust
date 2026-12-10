/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler (`newgrf/newgrf_act0.cpp`): `HandleChangeInfoResult`,
//! `InvokeGrfChangeInfoHandler`, `FeatureChangeInfo`, `SafeChangeInfo` and
//! `ReserveChangeInfo`, which `GrfActionHandler<0x00>` runs in the safety scan, reserve and
//! activation stages.
//!
//! The bodies run under the loader's contract (`newgrf_loading.rs`'s module comment): the
//! game-state mutex serializes them, the loader runs an action only with a live current file
//! and config, and every table the loader table names is process-lifetime. The reserve and
//! activation stages read through a C++ `ByteReader` the loader builds over the pseudo
//! sprite's bytes, which the property handlers move; a failed read returns through each
//! body to `DecodeSpecialSprite`. The handlers still written in C++ are the loader table's
//! leaves, which return false where the C++ handler threw.
use crate::debug::grf_msg;
use crate::newgrf::{GrfLoadingStage, GrfSpecFeature};
use crate::newgrf_bytereader::{
    ByteReader, ByteReaderRef, NativeByteReader, OTTDByteReaderSignal, Read,
};
use crate::newgrf_config::GRFConfigFlag;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::{ChangeInfoLeaf, Services, cur_grffile, disable_grf, grf_unsafe};
use crate::road_type::RoadTramType;
use crate::table::strings::{STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_UNKNOWN_PROPERTY};

/// `HandleChangeInfoResult`: whether the caller stops parsing the action after property
/// `property` of `feature` returned `cir`.
pub(crate) fn handle_change_info_result(
    s: &Services,
    caller: &str,
    cir: ChangeInfoResult,
    feature: GrfSpecFeature,
    property: u8,
) -> bool {
    match cir {
        ChangeInfoResult::CIR_DISABLED => {
            // Error has already been printed; just stop parsing
            true
        }

        ChangeInfoResult::CIR_SUCCESS => false,

        ChangeInfoResult::CIR_UNHANDLED => {
            grf_msg!(
                1,
                "{}: Ignoring property 0x{:02X} of feature 0x{:02X} (not implemented)",
                caller,
                property,
                feature.0
            );
            false
        }

        ChangeInfoResult::CIR_UNKNOWN | ChangeInfoResult::CIR_INVALID_ID => {
            if cir == ChangeInfoResult::CIR_UNKNOWN {
                grf_msg!(
                    0,
                    "{}: Unknown property 0x{:02X} of feature 0x{:02X}, disabling",
                    caller,
                    property,
                    feature.0
                );
            }

            // No debug message for an invalid ID, as it has already been output
            let error = disable_grf(
                s,
                if cir == ChangeInfoResult::CIR_INVALID_ID {
                    STR_NEWGRF_ERROR_INVALID_ID
                } else {
                    STR_NEWGRF_ERROR_UNKNOWN_PROPERTY
                },
                None,
            );
            if cir != ChangeInfoResult::CIR_INVALID_ID {
                (s.set_param_value)(error, 1, u32::from(property));
            }
            true
        }

        _ => crate::services_assert::not_reached(),
    }
}

/// One unported `GrfChangeInfoHandler` member, through its leaf.
fn change_info_leaf(
    leaf: ChangeInfoLeaf,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut result = ChangeInfoResult::CIR_SUCCESS;
    if leaf(first, last, prop, buf.native(), &raw mut result) {
        Ok(result)
    } else {
        Err(OTTDByteReaderSignal)
    }
}

/// `InvokeGrfChangeInfoHandler::Invoke`: the `GrfChangeInfoHandler` member of `feature` for
/// `stage`, `funcs` with each instantiation's `switch (stage)`. The members that only return
/// `CIR_UNHANDLED` share the last arm.
#[allow(
    unsafe_code,
    reason = "the loader's process-lifetime tables and the handlers' loader contract"
)]
pub(crate) fn invoke_grf_change_info_handler(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReaderRef<'_>,
    stage: GrfLoadingStage,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    use GrfLoadingStage as G;
    use GrfSpecFeature as F;
    // `funcs` must be listed in feature order: it ends at `GSF_BADGES`, and `GSF_SIGNALS` has
    // no invoker.
    if feature.0 > F::GSF_BADGES.0 || feature == F::GSF_SIGNALS {
        return Ok(ChangeInfoResult::CIR_UNKNOWN);
    }
    if stage != G::GLS_RESERVE && stage != G::GLS_ACTIVATION {
        crate::services_assert::not_reached();
    }

    // SAFETY: The module's contract: the tables are process-lifetime, and the loader runs an
    // action only with a live current file.
    unsafe {
        match (feature, stage) {
            (F::GSF_TRAINS, G::GLS_ACTIVATION) => {
                crate::engine_loading::properties::rail_vehicle_change_info(
                    s.engine(),
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_ROADVEHICLES, G::GLS_ACTIVATION) => {
                crate::engine_loading::properties::road_vehicle_change_info(
                    s.engine(),
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_SHIPS, G::GLS_ACTIVATION) => {
                crate::engine_loading::properties::ship_vehicle_change_info(
                    s.engine(),
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_AIRCRAFT, G::GLS_ACTIVATION) => {
                crate::engine_loading::properties::aircraft_vehicle_change_info(
                    s.engine(),
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_STATIONS, G::GLS_ACTIVATION) => {
                crate::station_definitions::station_change_info(
                    &crate::station_definitions::StationChangeCtx {
                        s: &*s.stations,
                        action2: s.action2(),
                        loading: s,
                        grffile: cur_grffile(s),
                    },
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_CANALS, G::GLS_ACTIVATION) => {
                change_info_leaf(s.canal_change_info, first, last, prop, buf)
            }
            (F::GSF_BRIDGES, G::GLS_ACTIVATION) => {
                change_info_leaf(s.bridge_change_info, first, last, prop, buf)
            }
            (F::GSF_HOUSES, G::GLS_ACTIVATION) => crate::house_definition::town_house_change_info(
                &*s.houses,
                s,
                cur_grffile(s),
                first,
                last,
                prop,
                buf,
            ),
            (F::GSF_GLOBALVAR, G::GLS_RESERVE) => {
                change_info_leaf(s.global_var_reserve_info, first, last, prop, buf)
            }
            (F::GSF_GLOBALVAR, G::GLS_ACTIVATION) => {
                change_info_leaf(s.global_var_change_info, first, last, prop, buf)
            }
            (F::GSF_INDUSTRYTILES, G::GLS_ACTIVATION) => {
                crate::industry::definitions::properties::industrytiles_change_info(
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                    s,
                )
            }
            (F::GSF_INDUSTRIES, G::GLS_ACTIVATION) => {
                crate::industry::definitions::properties::industries_change_info(
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                    s,
                )
            }
            (F::GSF_CARGOES, G::GLS_RESERVE) => {
                change_info_leaf(s.cargo_reserve_info, first, last, prop, buf)
            }
            (F::GSF_SOUNDFX, G::GLS_ACTIVATION) => {
                change_info_leaf(s.sound_effect_change_info, first, last, prop, buf)
            }
            (F::GSF_AIRPORTS, G::GLS_ACTIVATION) => {
                crate::airport_definitions::airport_change_info(
                    &*s.airports,
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_OBJECTS, G::GLS_ACTIVATION) => {
                change_info_leaf(s.object_change_info, first, last, prop, buf)
            }
            (F::GSF_RAILTYPES, G::GLS_RESERVE) => crate::type_definitions::rail_type_reserve_info(
                cur_grffile(s),
                first,
                last,
                prop,
                buf,
            ),
            (F::GSF_RAILTYPES, G::GLS_ACTIVATION) => {
                crate::type_definitions::rail_type_change_info(
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_AIRPORTTILES, G::GLS_ACTIVATION) => {
                crate::airport_definitions::airport_tiles_change_info(
                    &*s.airports,
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_ROADTYPES, G::GLS_RESERVE) => crate::type_definitions::road_type_reserve_info(
                cur_grffile(s),
                first,
                last,
                prop,
                buf,
                RoadTramType::RTT_ROAD,
            ),
            (F::GSF_ROADTYPES, G::GLS_ACTIVATION) => {
                crate::type_definitions::road_type_change_info(
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                    RoadTramType::RTT_ROAD,
                )
            }
            (F::GSF_TRAMTYPES, G::GLS_RESERVE) => crate::type_definitions::road_type_reserve_info(
                cur_grffile(s),
                first,
                last,
                prop,
                buf,
                RoadTramType::RTT_TRAM,
            ),
            (F::GSF_TRAMTYPES, G::GLS_ACTIVATION) => {
                crate::type_definitions::road_type_change_info(
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                    RoadTramType::RTT_TRAM,
                )
            }
            (F::GSF_ROADSTOPS, G::GLS_ACTIVATION) => {
                crate::station_definitions::road_stop_change_info(
                    &*s.stations,
                    cur_grffile(s),
                    first,
                    last,
                    prop,
                    buf,
                )
            }
            (F::GSF_BADGES, G::GLS_ACTIVATION) => {
                change_info_leaf(s.badge_change_info, first, last, prop, buf)
            }
            // The reserve stage of every other feature, and the activation stage of cargoes.
            _ => Ok(ChangeInfoResult::CIR_UNHANDLED),
        }
    }
}

/// `FeatureChangeInfo`: Action 0x00.
#[allow(
    unsafe_code,
    reason = "the loader's process-lifetime binding table (the module's contract)"
)]
pub(crate) fn feature_change_info(
    s: &Services,
    buf: &mut ByteReaderRef<'_>,
) -> Result<(), OTTDByteReaderSignal> {
    /* <00> <feature> <num-props> <num-info> <id> (<property <new-info>)...
     *
     * B feature
     * B num-props     how many properties to change per vehicle/station
     * B num-info      how many vehicles/stations to change
     * E id            ID of first vehicle/station to change, if num-info is
     *                 greater than one, this one and the following
     *                 vehicles/stations will be changed
     * B property      what property to change, depends on the feature
     * V new-info      new bytes of info (variable size; depends on properties) */

    let feature = GrfSpecFeature(buf.read_byte()?);
    let mut numprops = buf.read_byte()?;
    let numinfo = u32::from(buf.read_byte()?);
    let engine = u32::from(buf.read_extended_byte()?);

    if feature.0 >= GrfSpecFeature::GSF_END.0 {
        grf_msg!(
            1,
            "FeatureChangeInfo: Unsupported feature 0x{:02X}, skipping",
            feature.0
        );
        return Ok(());
    }

    grf_msg!(
        6,
        "FeatureChangeInfo: Feature 0x{:02X}, {} properties, to apply to {}+{}",
        feature.0,
        numprops,
        engine,
        numinfo
    );

    // Test if feature handles change.
    let cir_test =
        invoke_grf_change_info_handler(s, feature, 0, 0, 0, buf, GrfLoadingStage::GLS_ACTIVATION)?;
    if cir_test == ChangeInfoResult::CIR_UNHANDLED {
        return Ok(());
    }
    if cir_test == ChangeInfoResult::CIR_UNKNOWN {
        grf_msg!(
            1,
            "FeatureChangeInfo: Unsupported feature 0x{:02X}, skipping",
            feature.0
        );
        return Ok(());
    }

    // Mark the feature as used by the grf
    // SAFETY: The module's contract: the binding table is process-lifetime, and the current
    // file is live.
    unsafe {
        ((*s.bindings).mark_feature)(cur_grffile(s).as_ptr().cast_mut().cast(), feature.0);
    }

    while numprops != 0 && buf.has_data(1) {
        numprops -= 1;
        let prop = buf.read_byte()?;

        let cir = invoke_grf_change_info_handler(
            s,
            feature,
            engine,
            engine + numinfo,
            i32::from(prop),
            buf,
            GrfLoadingStage::GLS_ACTIVATION,
        )?;
        if handle_change_info_result(s, "FeatureChangeInfo", cir, feature, prop) {
            return Ok(());
        }
    }
    Ok(())
}

/// `SafeChangeInfo`: Action 0x00 (`GLS_SAFETYSCAN`).
pub(crate) fn safe_change_info(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    let feature = GrfSpecFeature(buf.read_byte()?);
    let numprops = buf.read_byte()?;
    let numinfo = u32::from(buf.read_byte()?);
    buf.read_extended_byte()?; // id

    if feature == GrfSpecFeature::GSF_BRIDGES && numprops == 1 {
        let prop = buf.read_byte()?;
        // Bridge property 0x0D is redefinition of sprite layout tables, which
        // is considered safe.
        if prop == 0x0D {
            return Ok(());
        }
    } else if feature == GrfSpecFeature::GSF_GLOBALVAR && numprops == 1 {
        let prop = buf.read_byte()?;
        // Engine ID Mappings are safe, if the source is static
        if prop == 0x11 {
            let mut is_safe = true;
            for _ in 0..numinfo {
                let source = buf.read_dword()?;
                buf.read_dword()?; // dest
                let grfconfig = (s.global().get_grf_config)(source, u32::MAX);
                if !grfconfig.is_null() && !s.flags(grfconfig.cast()).test(GRFConfigFlag::Static) {
                    is_safe = false;
                    break;
                }
            }
            if is_safe {
                return Ok(());
            }
        }
    }

    grf_unsafe(s);
    Ok(())
}

/// `ReserveChangeInfo`: Action 0x00 (`GLS_RESERVE`).
pub(crate) fn reserve_change_info(
    s: &Services,
    buf: &mut ByteReaderRef<'_>,
) -> Result<(), OTTDByteReaderSignal> {
    let feature = GrfSpecFeature(buf.read_byte()?);

    // Test if feature handles reservation.
    let cir_test =
        invoke_grf_change_info_handler(s, feature, 0, 0, 0, buf, GrfLoadingStage::GLS_RESERVE)?;
    if cir_test == ChangeInfoResult::CIR_UNHANDLED {
        return Ok(());
    }
    if cir_test == ChangeInfoResult::CIR_UNKNOWN {
        grf_msg!(
            1,
            "ReserveChangeInfo: Unsupported feature 0x{:02X}, skipping",
            feature.0
        );
        return Ok(());
    }

    let mut numprops = buf.read_byte()?;
    let numinfo = buf.read_byte()?;
    let index = buf.read_extended_byte()?;

    while numprops != 0 && buf.has_data(1) {
        numprops -= 1;
        let prop = buf.read_byte()?;

        let cir = invoke_grf_change_info_handler(
            s,
            feature,
            u32::from(index),
            u32::from(index) + u32::from(numinfo),
            i32::from(prop),
            buf,
            GrfLoadingStage::GLS_RESERVE,
        )?;
        if handle_change_info_result(s, "ReserveChangeInfo", cir, feature, prop) {
            return Ok(());
        }
    }
    Ok(())
}

/// A member's result for the fixtures' `GrfChangeInfoHandler` primary template: 1 after
/// writing the result, or 0 where a read failed, which the member throws.
#[allow(
    unsafe_code,
    reason = "the fixture's result, under the exports' contract"
)]
fn member_result(
    cir: Result<ChangeInfoResult, OTTDByteReaderSignal>,
    result: *mut ChangeInfoResult,
) -> u8 {
    match cir {
        Ok(cir) => {
            // SAFETY: The exports' contract: `result` is writable.
            unsafe { result.write(cir) };
            1
        }
        Err(OTTDByteReaderSignal) => 0,
    }
}

/// `GrfChangeInfoHandler<feature>::Reserve` for the fixtures that call it with their own
/// reader.
///
/// # Safety
/// `native` is a live reader the loader's reader table accepts, exclusively borrowed for the
/// call, `result` writable, and `_cur_gps.grffile` live.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_grf_change_info_reserve(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
    result: *mut ChangeInfoResult,
) -> u8 {
    // SAFETY: The caller's contract.
    let mut buf = unsafe { ByteReaderRef::new(native, s.reads()) };
    let cir = invoke_grf_change_info_handler(
        s,
        feature,
        first,
        last,
        prop,
        &mut buf,
        GrfLoadingStage::GLS_RESERVE,
    );
    member_result(cir, result)
}

/// `GrfChangeInfoHandler<feature>::Activation` for the fixtures that call it with their own
/// reader.
///
/// # Safety
/// As [`openttd_rust_grf_change_info_reserve`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_grf_change_info_activation(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    native: *mut NativeByteReader,
    result: *mut ChangeInfoResult,
) -> u8 {
    // SAFETY: The caller's contract.
    let mut buf = unsafe { ByteReaderRef::new(native, s.reads()) };
    let cir = invoke_grf_change_info_handler(
        s,
        feature,
        first,
        last,
        prop,
        &mut buf,
        GrfLoadingStage::GLS_ACTIVATION,
    );
    member_result(cir, result)
}
