/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler (`newgrf/newgrf_act0.cpp`): `HandleChangeInfoResult`,
//! `InvokeGrfChangeInfoHandler`, `FeatureChangeInfo`, `SafeChangeInfo` and
//! `ReserveChangeInfo`, which `GrfActionHandler<0x00>` runs in the safety scan, reserve and
//! activation stages.
//!
//! It also holds `SkipBadgeList` and both `ReadBadgeList`, which the property handlers of
//! several features call.
//!
//! The bodies run under the loader's contract (`newgrf_loading.rs`'s module comment): the
//! game-state mutex serializes them, the loader runs an action only with a live current file
//! and config, and every table the loader table names is process-lifetime. The property
//! handlers advance the loader's reader over the pseudo sprite; a failed read returns
//! through each body to `DecodeSpecialSprite`.
use crate::debug::grf_msg;
use crate::newgrf::{GRFFileRef, GrfLoadingStage, GrfSpecFeature};
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_config::GRFConfigFlag;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::{Services, cur_grffile, disable_grf, grf_unsafe};
use crate::newgrf_specs::BadgeList;
use crate::road_type::RoadTramType;
use crate::table::strings::{STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_UNKNOWN_PROPERTY};

/// `HandleChangeInfoResult`: whether the caller stops parsing the action after property
/// `property` of `feature` returned `cir`.
pub(crate) fn handle_change_info_result(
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
                feature.to_underlying()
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
                    feature.to_underlying()
                );
            }

            // No debug message for an invalid ID, as it has already been output
            let error = disable_grf(
                if cir == ChangeInfoResult::CIR_INVALID_ID {
                    STR_NEWGRF_ERROR_INVALID_ID
                } else {
                    STR_NEWGRF_ERROR_UNKNOWN_PROPERTY
                },
                None,
            );
            if cir != ChangeInfoResult::CIR_INVALID_ID {
                crate::newgrf_config::set_error_param_value(error, 1, u32::from(property));
            }
            true
        }

        _ => crate::services_assert::not_reached(),
    }
}

/// `InvokeGrfChangeInfoHandler::Invoke`: the `GrfChangeInfoHandler` member of `feature` for
/// `stage`. The original looks the feature up in `funcs`, a table listed in feature order
/// that ends at `GSF_BADGES` and holds no invoker for `GSF_SIGNALS`; each instantiation then
/// switches on the stage, as [`reserve`] and [`activation`] match on the feature.
pub(crate) fn invoke_grf_change_info_handler(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    stage: GrfLoadingStage,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    // A feature past `funcs`' end, or the `GSF_SIGNALS` hole, has no invoker.
    if feature > GrfSpecFeature::GSF_BADGES || feature == GrfSpecFeature::GSF_SIGNALS {
        return Ok(ChangeInfoResult::CIR_UNKNOWN);
    }
    match stage {
        GrfLoadingStage::GLS_RESERVE => reserve(s, feature, first, last, prop, buf),
        GrfLoadingStage::GLS_ACTIVATION => activation(s, feature, first, last, prop, buf),
        _ => crate::services_assert::not_reached(),
    }
}

/// `GrfChangeInfoHandler<feature>::Reserve`. The members that only return `CIR_UNHANDLED`
/// share the last arm.
fn reserve(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    use crate::type_definitions as types;
    use GrfSpecFeature as F;
    match feature {
        F::GSF_GLOBALVAR => crate::newgrf_act0_globalvar::global_var_reserve_info(
            s,
            cur_grffile(s),
            first,
            last,
            prop,
            buf,
        ),
        F::GSF_CARGOES => {
            crate::newgrf_act0_cargo::cargo_reserve_info(cur_grffile(s), first, last, prop, buf)
        }
        F::GSF_RAILTYPES => types::rail_type_reserve_info(cur_grffile(s), first, last, prop, buf),
        F::GSF_ROADTYPES => types::road_type_reserve_info(
            cur_grffile(s),
            first,
            last,
            prop,
            buf,
            RoadTramType::RTT_ROAD,
        ),
        F::GSF_TRAMTYPES => types::road_type_reserve_info(
            cur_grffile(s),
            first,
            last,
            prop,
            buf,
            RoadTramType::RTT_TRAM,
        ),
        _ => Ok(ChangeInfoResult::CIR_UNHANDLED),
    }
}

/// `GrfChangeInfoHandler<feature>::Activation`. Cargoes' member only returns `CIR_UNHANDLED`.
#[allow(
    unsafe_code,
    reason = "the loader's process-lifetime tables and the handlers' loader contract"
)]
fn activation(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    use crate::airport_definitions as airports;
    use crate::engine_loading::properties as vehicles;
    use crate::industry::definitions::properties as industries;
    use crate::station_definitions as stations;
    use crate::type_definitions as types;
    use GrfSpecFeature as F;
    let file = || cur_grffile(s);
    // SAFETY: The module's contract: the tables are process-lifetime, and the loader runs an
    // action only with a live current file.
    unsafe {
        match feature {
            F::GSF_TRAINS => {
                vehicles::rail_vehicle_change_info(s.engine(), file(), first, last, prop, buf)
            }
            F::GSF_ROADVEHICLES => {
                vehicles::road_vehicle_change_info(s.engine(), file(), first, last, prop, buf)
            }
            F::GSF_SHIPS => {
                vehicles::ship_vehicle_change_info(s.engine(), file(), first, last, prop, buf)
            }
            F::GSF_AIRCRAFT => {
                vehicles::aircraft_vehicle_change_info(s.engine(), file(), first, last, prop, buf)
            }
            F::GSF_STATIONS => {
                let c = stations::StationChangeCtx {
                    s: &*s.stations,
                    grffile: file(),
                };
                stations::station_change_info(&c, first, last, prop, buf)
            }
            F::GSF_CANALS => {
                crate::newgrf_act0_canals::canal_change_info(file(), first, last, prop, buf)
            }
            F::GSF_BRIDGES => {
                crate::newgrf_act0_bridges::bridge_change_info(file(), first, last, prop, buf)
            }
            F::GSF_HOUSES => crate::house_definition::town_house_change_info(
                &*s.houses,
                file(),
                first,
                last,
                prop,
                buf,
            ),
            F::GSF_GLOBALVAR => crate::newgrf_act0_globalvar::global_var_change_info(
                s,
                file(),
                first,
                last,
                prop,
                buf,
            ),
            F::GSF_INDUSTRYTILES => {
                industries::industrytiles_change_info(file(), first, last, prop, buf)
            }
            F::GSF_INDUSTRIES => {
                industries::industries_change_info(file(), first, last, prop, buf, s)
            }
            F::GSF_SOUNDFX => {
                crate::newgrf_act0_sounds::sound_effect_change_info(file(), first, last, prop, buf)
            }
            F::GSF_AIRPORTS => airports::airport_change_info(file(), first, last, prop, buf),
            F::GSF_OBJECTS => {
                crate::newgrf_act0_objects::object_change_info(file(), first, last, prop, buf)
            }
            F::GSF_RAILTYPES => types::rail_type_change_info(file(), first, last, prop, buf),
            F::GSF_AIRPORTTILES => {
                airports::airport_tiles_change_info(file(), first, last, prop, buf)
            }
            F::GSF_ROADTYPES => {
                types::road_type_change_info(file(), first, last, prop, buf, RoadTramType::RTT_ROAD)
            }
            F::GSF_TRAMTYPES => {
                types::road_type_change_info(file(), first, last, prop, buf, RoadTramType::RTT_TRAM)
            }
            F::GSF_ROADSTOPS => stations::road_stop_change_info(file(), first, last, prop, buf),
            F::GSF_BADGES => {
                crate::newgrf_act0_badges::badge_change_info(file(), first, last, prop, buf)
            }
            _ => Ok(ChangeInfoResult::CIR_UNHANDLED),
        }
    }
}

/// `FeatureChangeInfo`: Action 0x00.
pub(crate) fn feature_change_info(
    s: &Services,
    buf: &mut ByteReader,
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

    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
    let mut numprops = buf.read_byte()?;
    let numinfo = u32::from(buf.read_byte()?);
    let engine = u32::from(buf.read_extended_byte()?);

    if feature >= GrfSpecFeature::GSF_END {
        grf_msg!(
            1,
            "FeatureChangeInfo: Unsupported feature 0x{:02X}, skipping",
            feature.to_underlying()
        );
        return Ok(());
    }

    grf_msg!(
        6,
        "FeatureChangeInfo: Feature 0x{:02X}, {} properties, to apply to {}+{}",
        feature.to_underlying(),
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
            feature.to_underlying()
        );
        return Ok(());
    }

    // Mark the feature as used by the grf
    cur_grffile(s).grf_features_set(feature);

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
        if handle_change_info_result("FeatureChangeInfo", cir, feature, prop) {
            return Ok(());
        }
    }
    Ok(())
}

/// `SafeChangeInfo`: Action 0x00 (`GLS_SAFETYSCAN`).
#[expect(
    unsafe_code,
    reason = "a config `GetGRFConfig` returns (the module's contract)"
)]
pub(crate) fn safe_change_info(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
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
                let grfconfig = crate::newgrf_config::get_grf_config(source, u32::MAX);
                // SAFETY: The module's contract: a non-null config is live.
                if !grfconfig.is_null()
                    // SAFETY: The module's contract; the access ends with its statement.
                    && !unsafe { (*grfconfig).flags.test(GRFConfigFlag::Static) }
                {
                    is_safe = false;
                    break;
                }
            }
            if is_safe {
                return Ok(());
            }
        }
    }

    grf_unsafe();
    Ok(())
}

/// `ReserveChangeInfo`: Action 0x00 (`GLS_RESERVE`).
pub(crate) fn reserve_change_info(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);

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
            feature.to_underlying()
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
        if handle_change_info_result("ReserveChangeInfo", cir, feature, prop) {
            return Ok(());
        }
    }
    Ok(())
}

/// `SkipBadgeList`: skip a list of badges.
/// @param buf Buffer reader containing list of badges to skip.
pub(crate) fn skip_badge_list(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    let mut count = buf.read_word()?;
    while count > 0 {
        count -= 1;
        buf.read_word()?;
    }
    Ok(())
}

/// `ReadBadgeList`: read a list of badges.
/// @param buf Buffer reader containing list of badges to read.
/// @param feature The feature of the badge list.
/// @returns list of badges.
///
/// `file` is `_cur_gps.grffile`. A read that fails part way leaves the badges already read
/// marked as seen.
pub(crate) fn read_badge_list(
    file: GRFFileRef<'_>,
    buf: &mut ByteReader,
    feature: GrfSpecFeature,
) -> Result<Vec<BadgeID>, OTTDByteReaderSignal> {
    let mut count = buf.read_word()?;

    let mut badges = Vec::with_capacity(usize::from(count));

    while count > 0 {
        count -= 1;
        let local_index = buf.read_word()?;
        if usize::from(local_index) >= file.badge_list_size() {
            grf_msg!(
                1,
                "ReadBadgeList: Badge label {} out of range (max {}), skipping.",
                local_index,
                file.badge_list_size().wrapping_sub(1)
            );
            continue;
        }

        let index = file.badge_list(usize::from(local_index));

        // Is badge already present?
        if badges.contains(&index) {
            continue;
        }

        badges.push(index);
        crate::newgrf_badge::mark_badge_seen(index, feature);
    }

    Ok(badges)
}

/// `badges = ReadBadgeList(buf, feature)`, for the spec's native badge vector `badges`, which
/// the assignment replaces only once the whole list is read.
pub(crate) fn assign_badge_list(
    file: GRFFileRef<'_>,
    buf: &mut ByteReader,
    feature: GrfSpecFeature,
    badges: *mut BadgeList,
) -> Result<(), OTTDByteReaderSignal> {
    let ids = read_badge_list(file, buf, feature)?;
    (file.shared().badge_list_assign)(badges, ids.as_ptr().cast(), ids.len());
    Ok(())
}

/// The member a fixture calls: `GrfChangeInfoHandler<feature>::Reserve` or `Activation`, by
/// `stage`, with its arguments.
#[derive(Clone, Copy)]
struct ChangeInfoCall {
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    stage: GrfLoadingStage,
}

/// `GrfChangeInfoHandler<feature>::Reserve` or `Activation`, by `stage`, for the fixtures
/// that call a handler with their own bytes: 1 after writing the result and the bytes left,
/// or 0 where a read failed, which the member throws, with the bytes left written.
///
/// # Safety
/// `len` bytes at `data` stay readable and unchanged for the call, `result` and `left` are
/// writable, and `_cur_gps.grffile` is live.
#[allow(unsafe_code, reason = "export")]
unsafe fn change_info_export(
    s: &Services,
    call: ChangeInfoCall,
    (data, len): (*const u8, usize),
    (result, left): (*mut ChangeInfoResult, *mut usize),
) -> u8 {
    // SAFETY: The caller's contract for the bytes.
    let mut buf = unsafe { ByteReader::new(data, len) };
    let cir = invoke_grf_change_info_handler(
        s,
        call.feature,
        call.first,
        call.last,
        call.prop,
        &mut buf,
        call.stage,
    );
    // SAFETY: The caller's contract: `left` is writable.
    unsafe { left.write(buf.remaining()) };
    match cir {
        Ok(cir) => {
            // SAFETY: The caller's contract: `result` is writable.
            unsafe { result.write(cir) };
            1
        }
        Err(OTTDByteReaderSignal) => 0,
    }
}

/// `GrfChangeInfoHandler<feature>::Reserve` over `len` bytes at `data`.
///
/// # Safety
/// As [`change_info_export`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_grf_change_info_reserve(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    data: *const u8,
    len: usize,
    result: *mut ChangeInfoResult,
    left: *mut usize,
) -> u8 {
    // SAFETY: The caller's contract.
    unsafe {
        change_info_export(
            s,
            ChangeInfoCall {
                feature,
                first,
                last,
                prop,
                stage: GrfLoadingStage::GLS_RESERVE,
            },
            (data, len),
            (result, left),
        )
    }
}

/// `GrfChangeInfoHandler<feature>::Activation` over `len` bytes at `data`.
///
/// # Safety
/// As [`change_info_export`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_grf_change_info_activation(
    s: &Services,
    feature: GrfSpecFeature,
    first: u32,
    last: u32,
    prop: i32,
    data: *const u8,
    len: usize,
    result: *mut ChangeInfoResult,
    left: *mut usize,
) -> u8 {
    // SAFETY: The caller's contract.
    unsafe {
        change_info_export(
            s,
            ChangeInfoCall {
                feature,
                first,
                last,
                prop,
                stage: GrfLoadingStage::GLS_ACTIVATION,
            },
            (data, len),
            (result, left),
        )
    }
}

#[cfg(test)]
mod evidence_tests;
#[cfg(test)]
mod tests {
    use super::{read_badge_list, skip_badge_list};
    use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
    use crate::newgrf_badge_type::BadgeID;
    use crate::newgrf_bytereader::ByteReader;

    /// Property `0x08` of an industry tile (`newgrf/newgrf_act0_industries.cpp`) reserves a
    /// slot of `_industile_mngr` for each local ID it defines: from an empty mapping, IDs 0 and
    /// 1 of a version 8 file take the first two IDs from the offset.
    #[test]
    #[expect(
        unsafe_code,
        reason = "the handler over the test's file and the tile manager in an isolated child"
    )]
    fn defined_industry_tiles_reserve_ids_from_the_offset() {
        use crate::industry_type::IndustryGfx;
        use crate::newgrf_internal::ChangeInfoResult;

        extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("no assertion fails");
        }
        const NAME: &str = "newgrf_act0::tests::defined_industry_tiles_reserve_ids_from_the_offset";
        if crate::services_assert::isolate_test_check(NAME, no_assertion) {
            return;
        }
        let _managers = crate::override_manager::fixture::Managers::install();
        let mut record = GRFFile::new();
        record.grfid = 0x47_5475;
        record.grf_version = 8;
        let engine = crate::engine_loading::TEST_TABLE;
        let s = crate::newgrf_loading::table_with_engine(&engine);
        // SAFETY: The child's loader state; `record` is live for the calls.
        unsafe { (*crate::newgrf_loading::cur_gps()).grffile = &raw mut record };
        for id in 0..2_u16 {
            let substitute = [0_u8];
            // SAFETY: `substitute` is live for the call, and the child's storage and manager
            // are reached by nothing else.
            unsafe {
                let mut reader = ByteReader::new(substitute.as_ptr(), substitute.len());
                let first = u32::from(id);
                let result = super::invoke_grf_change_info_handler(
                    &s,
                    GrfSpecFeature::GSF_INDUSTRYTILES,
                    first,
                    first + 1,
                    8,
                    &mut reader,
                    crate::newgrf::GrfLoadingStage::GLS_ACTIVATION,
                );
                assert!(matches!(result, Ok(ChangeInfoResult::CIR_SUCCESS)));
                assert_eq!(
                    (*crate::override_manager::industile_mngr()).get_id(id, 0x47_5475),
                    IndustryGfx::NEW_INDUSTRYTILEOFFSET.base() + id
                );
            }
        }
    }

    /// One badge list: its bytes; the list read, or none where the read fails, and the bytes
    /// it leaves; the badges marked; whether the skip succeeds, and the bytes it leaves.
    type Case<'a> = (
        &'a [u8],
        Option<&'a [u32]>,
        usize,
        &'a [(u32, u8)],
        bool,
        usize,
    );

    /// `ReadBadgeList` and `SkipBadgeList` over the five lists of the retired native reader
    /// test: an empty sprite, no badges, a duplicate, a truncated second entry and an
    /// out-of-range index. A read that fails part way leaves the badges it read marked, and
    /// each case leaves the bytes the original leaves. `MarkBadgeSeen` marks the badges of the
    /// test's 43, of which the file maps only badge 42.
    #[test]
    #[expect(unsafe_code, reason = "readers over local arrays and the test's file")]
    fn badge_lists_read_and_skip_as_the_original() {
        let _badges = crate::newgrf_badge::testing::lock();
        let shared = &crate::test_tables::SHARED;
        // The file's badge list holds one badge, 42.
        let mut record = GRFFile::new();
        record.badge_list = crate::industrytype::NativeVec::from_vec(vec![BadgeID::from_base(42)]);
        // SAFETY: `record` is live for the test, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(shared, &raw const record) };
        let feature = GrfSpecFeature::GSF_INDUSTRIES;
        let industries = feature.to_underlying();
        let cases: [Case<'_>; 5] = [
            (&[], None, 0, &[], false, 0),
            (&[0, 0], Some(&[]), 0, &[], true, 0),
            (
                &[2, 0, 0, 0, 0, 0],
                Some(&[42]),
                0,
                &[(42, industries)],
                true,
                0,
            ),
            (&[2, 0, 0, 0, 0], None, 1, &[(42, industries)], false, 1),
            (
                &[2, 0, 0xFF, 0xFF, 0, 0],
                Some(&[42]),
                0,
                &[(42, industries)],
                true,
                0,
            ),
        ];
        crate::debug::tests::take();
        for (data, list, left, seen, skips, skip_left) in cases {
            crate::newgrf_badge::testing::fill(43);
            // SAFETY: `data` outlives the reader and is not written.
            let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
            let read = read_badge_list(file, &mut reader, feature).ok();
            let read: Option<Vec<u32>> =
                read.map(|ids| ids.into_iter().map(BadgeID::base).collect());
            assert_eq!(read.as_deref(), list, "{data:?}");
            assert_eq!(reader.remaining(), left, "{data:?}");
            let seen: Vec<(u32, crate::newgrf::GrfSpecFeatures)> = seen
                .iter()
                .map(|&(index, feature)| {
                    (
                        index,
                        crate::newgrf::GrfSpecFeatures::from_elements(&[
                            GrfSpecFeature::from_underlying(feature),
                        ]),
                    )
                })
                .collect();
            assert_eq!(crate::newgrf_badge::testing::seen(), seen, "{data:?}");
            // SAFETY: As above.
            let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
            assert_eq!(skip_badge_list(&mut reader).is_ok(), skips, "{data:?}");
            assert_eq!(reader.remaining(), skip_left, "{data:?}");
        }
        assert_eq!(
            crate::debug::tests::take(),
            [(
                "GrfMsgI".to_owned(),
                1,
                b"ReadBadgeList: Badge label 65535 out of range (max 0), skipping.".to_vec()
            )]
        );
    }
}
