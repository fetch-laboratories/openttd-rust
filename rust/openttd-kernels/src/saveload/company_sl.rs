/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `company_sl.cpp` and `compat/company_sl_compat.h`: code handling saving and loading of
//! company data. Holds the `PLYR` chunk, the companies of a savegame preview
//! (`LoadCheckData::companies`), the conversion of the oldest manager faces and the rebuilding
//! of the company statistics.
//!
//! The rows are company records (`company_base.rs`), which the tables address in place but for
//! their strings; a record is reached only between codec calls or through those addresses. The
//! company table and its pool are reached through the shared table the codec's services name.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condarr,
    sle_condref, sle_condvar, sle_sstr, sle_var, sleg_condsstr, sleg_condstruct,
    sleg_condstructlist, sleg_condvector, sleg_struct, sleg_structlist,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion,
    Status, VarTypes, corrupt, get_struct_list_length, iterate_array, set_array_index,
    set_struct_list_length, shared_services, version_before,
};
use crate::base_station_base::{self, Station};
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_type::CargoType;
use crate::company::{CompanyEconomyEntry, CompanyRef, Finances};
use crate::company_base::{Company, CompanyInfrastructure, CompanyPoolSource};
use crate::company_identity::set_company_colour;
use crate::company_manager_face::{
    FaceVar, FaceVarType, find_company_manager_face_label, get_company_manager_face_spec,
};
use crate::company_type::{CompanyID, CompanyManagerFace, MAX_HISTORY_QUARTERS, Owner};
use crate::economy_type::{
    LEVELCROSSING_TRACKBIT_FACTOR, LOCK_DEPOT_TILE_FACTOR, TUNNELBRIDGE_TRACKBIT_FACTOR,
};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::livery::{Livery, LiveryFlag, LiveryFlags, LiveryScheme};
use crate::map_func::{Map, World};
use crate::math::is_inside_mm;
use crate::raw_field::{read_field, write_field};
use crate::road_type::{ROADTRAMTYPES, RoadType};
use crate::services::{ByteSpan, Services};
use crate::station_type::{StationFacility, StationType};
use crate::strings_func::get_string_tab;
use crate::strings_type::{
    SPECSTR_ANDCO_NAME, SPECSTR_COMPANY_NAME_END, SPECSTR_COMPANY_NAME_START,
    SPECSTR_PRESIDENT_NAME, SPECSTR_SILLY_NAME, StringID, StringTab,
};
use crate::table::strings::{
    STR_FACE_CHIN, STR_FACE_COLLAR, STR_FACE_EARRING, STR_FACE_EYEBROWS, STR_FACE_EYECOLOUR,
    STR_FACE_GLASSES, STR_FACE_HAIR, STR_FACE_JACKET, STR_FACE_LIPS, STR_FACE_MOUSTACHE,
    STR_FACE_NOSE, STR_FACE_TIE, STR_GAME_SAVELOAD_NOT_AVAILABLE, STR_NULL, STR_SV_UNNAMED,
};
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::tracks_overlap;
use crate::transport_type::TransportType;
use crate::tunnelbridge::get_tunnel_bridge_length;
use crate::water_map::{LockPart, WaterClass};
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::offset_of;

/// `FindFaceVar`: search for a face variable by type and name. Returns the face variable if
/// present.
fn find_face_var(
    style: &'static [FaceVar],
    r#type: FaceVarType,
    name: StringID,
) -> Option<&'static FaceVar> {
    style
        .iter()
        .find(|facevar| facevar.r#type == r#type && facevar.name == name)
}

/// `ConvertFromOldCompanyManagerFace`: converts an old company manager's face format to the
/// new company manager's face format. Returns the face in the new format.
///
/// Meaning of the bits in the old face (some bits are used in several times):
/// - 4 and 5: chin
/// - 6 to 9: eyebrows
/// - 10 to 13: nose
/// - 13 to 15: lips (also moustache for males)
/// - 16 to 19: hair
/// - 20 to 22: eye colour
/// - 20 to 27: tie, ear rings etc.
/// - 28 to 30: glasses
/// - 19, 26 and 27: race (bit 27 set and bit 19 equal to bit 26 = black, otherwise white)
/// - 31: gender (0 = male, 1 = female)
pub(crate) fn convert_from_old_company_manager_face(face: u32) -> CompanyManagerFace {
    let mut cmf = CompanyManagerFace::default();

    if has_bit(face, 31) {
        cmf.style += 1;
    }
    if has_bit(face, 27) && (has_bit(face, 26) == has_bit(face, 19)) {
        cmf.style += 2;
    }

    let spec = get_company_manager_face_spec(cmf.style).expect("one of the four styles");
    let vars = spec.face_vars;

    cmf.style_label = ByteSpan::of(spec.label);

    let toggle = |name| find_face_var(vars, FaceVarType::Toggle, name);
    let sprite = |name| find_face_var(vars, FaceVarType::Sprite, name);

    if let Some(var) = toggle(STR_FACE_GLASSES) {
        var.set_bits(&mut cmf, u32::from(gb(face, 28, 3) <= 1));
    }
    if let Some(var) = find_face_var(vars, FaceVarType::Palette, STR_FACE_EYECOLOUR) {
        var.set_bits(&mut cmf, gb(face, 20, 3).clamp(5, 7) - 5);
    }
    for (name, old) in [
        (STR_FACE_CHIN, gb(face, 4, 2)),
        (STR_FACE_EYEBROWS, gb(face, 6, 4)),
        (STR_FACE_HAIR, gb(face, 16, 4)),
        (STR_FACE_JACKET, gb(face, 20, 2)),
        (STR_FACE_COLLAR, gb(face, 22, 2)),
    ] {
        if let Some(var) = sprite(name) {
            var.set_bits(&mut cmf, var.scale_bits(old));
        }
    }
    if let Some(var) = sprite(STR_FACE_GLASSES) {
        var.set_bits(&mut cmf, gb(face, 28, 1));
    }

    let mut lips = gb(face, 10, 4);
    if cmf.style != 1 && cmf.style != 3 && lips < 4 {
        if let Some(var) = toggle(STR_FACE_MOUSTACHE) {
            var.set_bits(&mut cmf, 1);
        }
        if let Some(var) = sprite(STR_FACE_MOUSTACHE) {
            var.set_bits(&mut cmf, lips.max(1) - 1);
        }
    } else {
        if let Some(var) = sprite(STR_FACE_LIPS) {
            if cmf.style == 0 || cmf.style == 2 {
                lips = lips * 15 / 16;
                lips = lips.wrapping_sub(3);
                if cmf.style == 2 && lips > 8 {
                    lips = 0;
                }
            } else {
                lips = var.scale_bits(lips);
            }
            var.set_bits(&mut cmf, lips);
        }

        if let Some(var) = sprite(STR_FACE_NOSE) {
            let mut nose = gb(face, 13, 3);
            if cmf.style == 1 {
                nose = (((nose * 3) >> 3) * 3) >> 2; // There is 'hole' in the nose sprites for women
            } else {
                nose = var.scale_bits(nose);
            }
            var.set_bits(&mut cmf, nose);
        }
    }

    if let Some(var) = sprite(STR_FACE_TIE) {
        let tie = gb(face, 24, 4);
        var.set_bits(&mut cmf, var.scale_bits(tie / 2));
    }

    if let Some(var) = sprite(STR_FACE_EARRING) {
        let earring = gb(face, 24, 4);
        // Not all women have an earring
        if earring < 3
            && let Some(has_earring) = toggle(STR_FACE_EARRING)
        {
            has_earring.set_bits(&mut cmf, 1);
            var.set_bits(&mut cmf, earring);
        }
    }

    cmf
}

/// `AfterLoadCompanyStats`: rebuilding of company statistics after loading a savegame.
///
/// The walk calls nothing that allocates the map or changes the company pool, so one `World`
/// and one view of the pool serve it.
#[expect(
    unsafe_code,
    reason = "field-sized additions to live companies' records"
)]
fn after_load_company_stats(s: &Services) {
    let companies = s.company_pool();

    /* Reset infrastructure statistics to zero. */
    for c in crate::company_base::iterate(&companies, 0) {
        write_field!(c, infrastructure, CompanyInfrastructure::default());
    }

    /* Collect airport count. */
    for st in Station::iterate(s) {
        let owner = base_station_base::owner(st);
        if base_station_base::facilities(st).test(StationFacility::Airport)
            && crate::company_base::is_valid_id(&companies, owner)
        {
            // SAFETY: A valid company's live record.
            unsafe {
                CompanyInfrastructure::add_airport(
                    CompanyRef::get(&companies, owner).infrastructure(),
                    1,
                );
            }
        }
    }

    let w = &World::new(s);
    let company =
        |owner: Owner| CompanyRef::get_if_valid(&companies, owner).map(CompanyRef::infrastructure);
    /* Iterate all present road types as each can have a different owner. */
    let road_types = |tile: TileIndex| {
        ROADTRAMTYPES
            .into_iter()
            .map(move |rtt| (rtt, w.get_road_type(tile, rtt)))
            .filter(|&(_, rt)| rt != RoadType::INVALID_ROADTYPE)
    };
    let canal = |tile: TileIndex| {
        if w.get_water_class(tile) == WaterClass::Canal
            && let Some(c) = company(w.owner(tile))
        {
            // SAFETY: As above.
            unsafe { CompanyInfrastructure::add_water(c, 1) };
        }
    };
    for tile in Map::iterate(w.types.count()) {
        match w.kind(tile) {
            TileType::MP_RAILWAY => {
                if let Some(c) = company(w.owner(tile)) {
                    let mut pieces = 1;
                    if w.is_plain_rail(tile) {
                        let bits = w.get_track_bits(tile);
                        pieces = bits.to_underlying().count_ones();
                        if tracks_overlap(bits) {
                            pieces *= pieces;
                        }
                    }
                    // SAFETY: As above; a rail tile's type is below `RAILTYPE_END`.
                    unsafe { CompanyInfrastructure::add_rail(c, w.get_rail_type(tile), pieces) };

                    if w.has_signals(tile) {
                        let signals = w.get_present_signals(tile).count_ones();
                        // SAFETY: As above.
                        unsafe { CompanyInfrastructure::add_signal(c, signals) };
                    }
                }
            }

            TileType::MP_ROAD => {
                if w.is_level_crossing(tile)
                    && let Some(c) = company(w.owner(tile))
                {
                    let rt = w.get_rail_type(tile);
                    // SAFETY: As above.
                    unsafe {
                        CompanyInfrastructure::add_rail(c, rt, LEVELCROSSING_TRACKBIT_FACTOR);
                    }
                }

                for (rtt, rt) in road_types(tile) {
                    let owner = if w.is_road_depot(tile) {
                        w.owner(tile)
                    } else {
                        w.get_road_owner(tile, rtt)
                    };
                    if let Some(c) = company(owner) {
                        /* A level crossings and depots have two road bits. */
                        let bits = if w.is_normal_road(tile) {
                            w.get_road_bits(tile, rtt).to_underlying().count_ones()
                        } else {
                            2
                        };
                        // SAFETY: As above; a present road type is below `ROADTYPE_END`.
                        unsafe { CompanyInfrastructure::add_road(c, rt, bits) };
                    }
                }
            }

            TileType::MP_STATION => {
                let c = company(w.owner(tile));
                let station_type = w.get_station_type(tile);
                if let Some(c) = c
                    && station_type != StationType::Airport
                    && !w.is_buoy(tile)
                {
                    // SAFETY: As above.
                    unsafe { CompanyInfrastructure::add_station(c, 1) };
                }

                match station_type {
                    StationType::Rail | StationType::RailWaypoint => {
                        if let Some(c) = c
                            && !w.is_station_tile_blocked(tile)
                        {
                            // SAFETY: As above.
                            unsafe { CompanyInfrastructure::add_rail(c, w.get_rail_type(tile), 1) };
                        }
                    }

                    StationType::Bus | StationType::Truck | StationType::RoadWaypoint => {
                        for (rtt, rt) in road_types(tile) {
                            if let Some(c) = company(w.get_road_owner(tile, rtt)) {
                                // A road stop has two road bits.
                                // SAFETY: As above.
                                unsafe { CompanyInfrastructure::add_road(c, rt, 2) };
                            }
                        }
                    }

                    StationType::Dock | StationType::Buoy => {
                        if w.get_water_class(tile) == WaterClass::Canal
                            && let Some(c) = c
                        {
                            // SAFETY: As above.
                            unsafe { CompanyInfrastructure::add_water(c, 1) };
                        }
                    }

                    _ => {}
                }
            }

            TileType::MP_WATER => {
                if (w.is_ship_depot(tile) || w.is_lock(tile))
                    && let Some(c) = company(w.owner(tile))
                {
                    if w.is_ship_depot(tile) {
                        // SAFETY: As above.
                        unsafe { CompanyInfrastructure::add_water(c, LOCK_DEPOT_TILE_FACTOR) };
                    }
                    if w.is_lock(tile) && w.get_lock_part(tile) == LockPart::Middle {
                        /* The middle tile specifies the owner of the lock. */
                        // SAFETY: As above.
                        unsafe { CompanyInfrastructure::add_water(c, 3 * LOCK_DEPOT_TILE_FACTOR) };
                        continue; // do not count the middle tile as canal
                    }
                }
                canal(tile);
            }

            TileType::MP_OBJECT => canal(tile),

            TileType::MP_TUNNELBRIDGE => {
                /* Only count the tunnel/bridge if we're on the northern end tile. */
                let other_end = w.get_other_tunnel_bridge_end(tile);
                if tile < other_end {
                    /* Count each tunnel/bridge TUNNELBRIDGE_TRACKBIT_FACTOR times to simulate
                     * the higher structural maintenance needs, and don't forget the end tiles. */
                    let len = get_tunnel_bridge_length(w.dimensions, tile, other_end)
                        .wrapping_add(2)
                        .wrapping_mul(TUNNELBRIDGE_TRACKBIT_FACTOR);

                    match w.get_tunnel_bridge_transport_type(tile) {
                        TransportType::TRANSPORT_RAIL => {
                            if let Some(c) = company(w.owner(tile)) {
                                let rt = w.get_rail_type(tile);
                                // SAFETY: As above.
                                unsafe { CompanyInfrastructure::add_rail(c, rt, len) };
                            }
                        }

                        TransportType::TRANSPORT_ROAD => {
                            for (rtt, rt) in road_types(tile) {
                                if let Some(c) = company(w.get_road_owner(tile, rtt)) {
                                    // A full diagonal road has two road bits.
                                    let bits = len.wrapping_mul(2);
                                    // SAFETY: As above.
                                    unsafe { CompanyInfrastructure::add_road(c, rt, bits) };
                                }
                            }
                        }

                        TransportType::TRANSPORT_WATER => {
                            if let Some(c) = company(w.owner(tile)) {
                                // SAFETY: As above.
                                unsafe { CompanyInfrastructure::add_water(c, len) };
                            }
                        }

                        _ => {}
                    }
                }
            }

            _ => {}
        }
    }
}

/// [`after_load_company_stats`] for `AfterLoadGame` and the cache check.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_after_load_company_stats(s: &Services) {
    after_load_company_stats(s);
}

/// `CompanyOldAI`: we do need to read this single value, as the bigger it gets, the more data
/// is stored.
#[derive(Default)]
struct CompanyOldAI {
    num_build_rec: u8,
}

/// The common members of a company's struct handler: its tables and its load description.
macro_rules! descriptions {
    ($description:expr, $compat:expr) => {
        fn description(&self) -> &'static [SaveLoad] {
            $description
        }

        fn compat_description(&self) -> &'static [SaveLoadCompat] {
            $compat
        }

        fn load_description(&self) -> &LoadDescription {
            &self.0
        }
    };
}

/// `SlCompanyOldAIBuildRec`: the build records of a [`CompanyOldAI`], which are skipped.
struct SlCompanyOldAIBuildRec(LoadDescription);
static SL_COMPANY_OLD_AI_BUILD_REC: SlCompanyOldAIBuildRec =
    SlCompanyOldAIBuildRec(LoadDescription::new());

/// Original field order for `SlCompanyOldAIBuildRec`.
static COMPANY_OLD_AI_BUILDREC_COMPAT: [SaveLoadCompat; 5] = [
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(8, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
];

impl StructHandler for SlCompanyOldAIBuildRec {
    #[expect(unsafe_code, reason = "reads the staged value")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let num_build_rec = read_field!(object.cast::<CompanyOldAI>(), num_build_rec);
        for _ in 0..num_build_rec {
            sl_object(services, std::ptr::null_mut(), self.0.get())?;
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&[], &COMPANY_OLD_AI_BUILDREC_COMPAT);
}

/// `SlCompanyOldAI`: the state of the AI of old savegames, which is skipped.
struct SlCompanyOldAI(LoadDescription);
static SL_COMPANY_OLD_AI: SlCompanyOldAI = SlCompanyOldAI(LoadDescription::new());

/// `SlCompanyOldAI::description`, over [`CompanyOldAI`].
static COMPANY_OLD_AI_DESC: [SaveLoad; 2] = [
    sle_condvar(
        b"num_build_rec",
        offset_of!(CompanyOldAI, num_build_rec),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_107,
    ),
    sleg_structlist(b"buildrec", &SL_COMPANY_OLD_AI_BUILD_REC),
];

/// Original field order for `SlCompanyOldAI`.
static COMPANY_OLD_AI_COMPAT: [SaveLoadCompat; 23] = [
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_13),
    slc_null(4, SaveLoadVersion::SLV_13, SaveLoadVersion::SLV_107),
    slc_null(8, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_var(b"num_build_rec"),
    slc_null(3, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(4, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_69),
    slc_null(4, SaveLoadVersion::SLV_69, SaveLoadVersion::SLV_107),
    slc_null(
        18,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_107,
    ),
    slc_null(
        20,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_107,
    ),
    slc_null(
        32,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_107,
    ),
    slc_null(64, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_107),
    slc_var(b"buildrec"),
];

impl StructHandler for SlCompanyOldAI {
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if !CompanyRef(object.cast()).is_ai() {
            return Ok(());
        }

        let mut old_ai = CompanyOldAI::default();
        sl_object(services, (&raw mut old_ai).cast(), self.0.get())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&COMPANY_OLD_AI_DESC, &COMPANY_OLD_AI_COMPAT);
}

/// `SlCompanySettings`: a company's `settings` and the head of its renewal list.
struct SlCompanySettings(LoadDescription);
static SL_COMPANY_SETTINGS: SlCompanySettings = SlCompanySettings(LoadDescription::new());

/// `SlCompanySettings::description`, over the company.
static COMPANY_SETTINGS_DESC: [SaveLoad; 10] = [
    /* Engine renewal settings */
    sle_condref(
        b"engine_renew_list",
        offset_of!(Company, renewal_head),
        SLRefType::REF_ENGINE_RENEWS,
        SaveLoadVersion::SLV_19,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.engine_renew",
        offset_of!(Company, settings.engine_renew),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_16,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.engine_renew_months",
        offset_of!(Company, settings.engine_renew_months),
        VarTypes::SLE_INT16,
        SaveLoadVersion::SLV_16,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.engine_renew_money",
        offset_of!(Company, settings.engine_renew_money),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_16,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.renew_keep_length",
        offset_of!(Company, settings.renew_keep_length),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_2,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    /* Default vehicle settings */
    sle_condvar(
        b"settings.vehicle.servint_ispercent",
        offset_of!(Company, settings.vehicle.servint_ispercent),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_120,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.vehicle.servint_trains",
        offset_of!(Company, settings.vehicle.servint_trains),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_120,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.vehicle.servint_roadveh",
        offset_of!(Company, settings.vehicle.servint_roadveh),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_120,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.vehicle.servint_aircraft",
        offset_of!(Company, settings.vehicle.servint_aircraft),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_120,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"settings.vehicle.servint_ships",
        offset_of!(Company, settings.vehicle.servint_ships),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_120,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `SlCompanySettings`.
static COMPANY_SETTINGS_COMPAT: [SaveLoadCompat; 12] = [
    slc_null(512, SaveLoadVersion::SLV_16, SaveLoadVersion::SLV_19),
    slc_var(b"engine_renew_list"),
    slc_var(b"settings.engine_renew"),
    slc_var(b"settings.engine_renew_months"),
    slc_var(b"settings.engine_renew_money"),
    slc_var(b"settings.renew_keep_length"),
    slc_var(b"settings.vehicle.servint_ispercent"),
    slc_var(b"settings.vehicle.servint_trains"),
    slc_var(b"settings.vehicle.servint_roadveh"),
    slc_var(b"settings.vehicle.servint_aircraft"),
    slc_var(b"settings.vehicle.servint_ships"),
    slc_null(63, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

impl StructHandler for SlCompanySettings {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, object, self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, object, self.0.get())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, object, self.description())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&COMPANY_SETTINGS_DESC, &COMPANY_SETTINGS_COMPAT);
}

/// `SlCompanyEconomy`: the economy of a company's current quarter.
struct SlCompanyEconomy(LoadDescription);
static SL_COMPANY_ECONOMY: SlCompanyEconomy = SlCompanyEconomy(LoadDescription::new());

/// `NUM_CARGO`.
const NUM_CARGO: u16 = CargoType::NUM_CARGO.base() as u16;

/// `SlCompanyEconomy::description`, over a [`CompanyEconomyEntry`].
static COMPANY_ECONOMY_DESC: [SaveLoad; 10] = [
    sle_condvar(
        b"income",
        offset_of!(CompanyEconomyEntry, income),
        VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_2,
    ),
    sle_condvar(
        b"income",
        offset_of!(CompanyEconomyEntry, income),
        VarTypes::SLE_INT64,
        SaveLoadVersion::SLV_2,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"expenses",
        offset_of!(CompanyEconomyEntry, expenses),
        VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_2,
    ),
    sle_condvar(
        b"expenses",
        offset_of!(CompanyEconomyEntry, expenses),
        VarTypes::SLE_INT64,
        SaveLoadVersion::SLV_2,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"company_value",
        offset_of!(CompanyEconomyEntry, company_value),
        VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_2,
    ),
    sle_condvar(
        b"company_value",
        offset_of!(CompanyEconomyEntry, company_value),
        VarTypes::SLE_INT64,
        SaveLoadVersion::SLV_2,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"delivered_cargo[NUM_CARGO - 1]",
        offset_of!(CompanyEconomyEntry, delivered_cargo)
            + (NUM_CARGO as usize - 1) * size_of::<u32>(),
        VarTypes::SLE_INT32,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_170,
    ),
    sle_condarr(
        b"delivered_cargo",
        offset_of!(CompanyEconomyEntry, delivered_cargo),
        VarTypes::SLE_UINT32,
        32,
        SaveLoadVersion::SLV_170,
        SaveLoadVersion::SLV_EXTEND_CARGOTYPES,
    ),
    sle_condarr(
        b"delivered_cargo",
        offset_of!(CompanyEconomyEntry, delivered_cargo),
        VarTypes::SLE_UINT32,
        NUM_CARGO,
        SaveLoadVersion::SLV_EXTEND_CARGOTYPES,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_var(
        b"performance_history",
        offset_of!(CompanyEconomyEntry, performance_history),
        VarTypes::SLE_INT32,
    ),
];

/// Original field order for `SlCompanyEconomy`.
static COMPANY_ECONOMY_COMPAT: [SaveLoadCompat; 6] = [
    slc_var(b"income"),
    slc_var(b"expenses"),
    slc_var(b"company_value"),
    slc_var(b"delivered_cargo[NUM_CARGO - 1]"),
    slc_var(b"delivered_cargo"),
    slc_var(b"performance_history"),
];

/// `&c->Finances()` of the company the codec passes.
fn finances(object: *mut c_void) -> *mut Finances {
    CompanyRef(object.cast()).finances()
}

/// `&c->Finances().cur_economy`.
#[expect(unsafe_code, reason = "the address of a live record's member")]
fn cur_economy(object: *mut c_void) -> *mut c_void {
    // SAFETY: The live company the codec passes; no reference is made.
    unsafe { &raw mut (*finances(object)).cur_economy }.cast()
}

/// `&c->Finances().old_economy[i]`.
#[expect(unsafe_code, reason = "the address of a live record's member")]
fn old_economy(object: *mut c_void, i: u8) -> *mut c_void {
    // SAFETY: As `cur_economy`; the callers keep `i` below `num_valid_stat_ent`, at most the
    // array's length.
    unsafe {
        (&raw mut (*finances(object)).old_economy)
            .cast::<CompanyEconomyEntry>()
            .add(usize::from(i))
    }
    .cast()
}

impl StructHandler for SlCompanyEconomy {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, cur_economy(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, cur_economy(object), self.0.get())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, cur_economy(object), self.description())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&COMPANY_ECONOMY_DESC, &COMPANY_ECONOMY_COMPAT);
}

/// `SlCompanyOldEconomy`: the economies of a company's last quarters.
struct SlCompanyOldEconomy(LoadDescription);
static SL_COMPANY_OLD_ECONOMY: SlCompanyOldEconomy = SlCompanyOldEconomy(LoadDescription::new());

impl StructHandler for SlCompanyOldEconomy {
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let count = read_field!(finances(object), num_valid_stat_ent);
        set_struct_list_length(services, usize::from(count));
        for i in 0..count {
            sl_object(services, old_economy(object, i), self.description())?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "field-sized access to the live record")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's `uint8_t` of a length of at most `UINT8_MAX`"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            let length = get_struct_list_length(services, usize::from(u8::MAX))?;
            write_field!(finances(object), num_valid_stat_ent, length as u8);
        }
        let count = read_field!(finances(object), num_valid_stat_ent);
        if usize::from(count) > MAX_HISTORY_QUARTERS {
            return Err(corrupt("Too many old economy entries"));
        }

        for i in 0..count {
            sl_object(services, old_economy(object, i), self.0.get())?;
        }
        Ok(())
    }

    /// Inherited from `SlCompanyEconomy`.
    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        SL_COMPANY_ECONOMY.fix_pointers(services, object)
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&COMPANY_ECONOMY_DESC, &COMPANY_ECONOMY_COMPAT);
}

/// `SlCompanyLiveries`: a company's liveries.
struct SlCompanyLiveries(LoadDescription);
static SL_COMPANY_LIVERIES: SlCompanyLiveries = SlCompanyLiveries(LoadDescription::new());

/// `SlCompanyLiveries::description`, over a [`Livery`].
static COMPANY_LIVERIES_DESC: [SaveLoad; 3] = [
    sle_condvar(
        b"in_use",
        offset_of!(Livery, in_use),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_34,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"colour1",
        offset_of!(Livery, colour1),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_34,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"colour2",
        offset_of!(Livery, colour2),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_34,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `SlCompanyLiveries`.
static COMPANY_LIVERIES_COMPAT: [SaveLoadCompat; 3] =
    [slc_var(b"in_use"), slc_var(b"colour1"), slc_var(b"colour2")];

/// `LS_END`.
const LS_END: usize = LiveryScheme::LS_END.to_underlying() as usize;

/// `GetNumLiveries`: get the number of liveries used by this savegame version.
fn get_num_liveries(
    services: &OpenTTDSaveLoadServices,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    if version_before(SaveLoadVersion::SLV_63) {
        return Ok(LS_END - 4);
    }
    if version_before(SaveLoadVersion::SLV_85) {
        return Ok(LS_END - 2);
    }
    if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
        return Ok(LS_END);
    }
    /* Read from the savegame how long the list is. */
    get_struct_list_length(services, LS_END)
}

/// The conversions of a loaded livery `i` from before `SLV_GROUP_LIVERIES`.
fn update_in_use(liveries: &mut [Livery; LS_END], i: usize) {
    let default = liveries[usize::from(LiveryScheme::LS_DEFAULT.to_underlying())];
    let both = LiveryFlags::from_element(LiveryFlag::Primary)
        | LiveryFlags::from_element(LiveryFlag::Secondary);
    let livery = &mut liveries[i];
    if livery.in_use.any(both) {
        livery.in_use = both;
    } else {
        livery.colour1 = default.colour1;
        livery.colour2 = default.colour2;
    }
}

/// The liveries an old savegame lacks, in the places its later ones took.
fn insert_liveries(liveries: &mut [Livery; LS_END]) {
    const fn at(scheme: LiveryScheme) -> usize {
        scheme.to_underlying() as usize
    }

    if version_before(SaveLoadVersion::SLV_85) {
        /* We want to insert some liveries somewhere in between. This means some have to be moved. */
        let freight_wagon = at(LiveryScheme::LS_FREIGHT_WAGON);
        liveries.copy_within(freight_wagon - 2..LS_END - 2, freight_wagon);
        liveries[at(LiveryScheme::LS_PASSENGER_WAGON_MONORAIL)] =
            liveries[at(LiveryScheme::LS_MONORAIL)];
        liveries[at(LiveryScheme::LS_PASSENGER_WAGON_MAGLEV)] =
            liveries[at(LiveryScheme::LS_MAGLEV)];
    }

    if version_before(SaveLoadVersion::SLV_63) {
        /* Copy bus/truck liveries over to trams */
        liveries[at(LiveryScheme::LS_PASSENGER_TRAM)] = liveries[at(LiveryScheme::LS_BUS)];
        liveries[at(LiveryScheme::LS_FREIGHT_TRAM)] = liveries[at(LiveryScheme::LS_TRUCK)];
    }
}

impl StructHandler for SlCompanyLiveries {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let c = CompanyRef(object.cast());
        set_struct_list_length(services, LS_END);
        for i in LiveryScheme::LS_BEGIN.to_underlying()..LiveryScheme::LS_END.to_underlying() {
            let livery = c.livery(LiveryScheme::from_underlying(i));
            sl_object(services, livery.cast(), self.description())?;
        }
        Ok(())
    }

    #[expect(
        unsafe_code,
        reason = "converts the live record's liveries between codec calls"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let num_liveries = get_num_liveries(services)?;
        let update = version_before(SaveLoadVersion::SLV_GROUP_LIVERIES);
        let c = object.cast::<Company>();

        for i in 0..num_liveries {
            // SAFETY: The live company the codec passes; `i` is below `LS_END`, and the borrow
            // for the conversion starts after the codec returned and ends with it.
            unsafe {
                sl_object(services, (&raw mut (*c).livery[i]).cast(), self.0.get())?;
                if update && i != usize::from(LiveryScheme::LS_DEFAULT.to_underlying()) {
                    update_in_use(&mut (*c).livery, i);
                }
            }
        }

        // SAFETY: As above; the codec is done with the liveries.
        insert_liveries(unsafe { &mut (*c).livery });
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&COMPANY_LIVERIES_DESC, &COMPANY_LIVERIES_COMPAT);
}

/// `SlAllowListData`: the keys of a company's allow list.
struct SlAllowListData(LoadDescription);
static SL_ALLOW_LIST_DATA: SlAllowListData = SlAllowListData(LoadDescription::new());

/// `SlAllowListData::description`, over a `KeyWrapper`, one staged key.
static ALLOW_LIST_DATA_DESC: [SaveLoad; 1] = [sle_sstr(b"key", 0, VarTypes::SLE_STR)];

impl StructHandler for SlAllowListData {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let c = CompanyRef(object.cast());
        let count = c.allow_list_len();
        set_struct_list_length(services, count);

        let mut key: Vec<u8> = Vec::new();
        for index in 0..count {
            c.copy_allow_list_key(index, &mut key);
            sl_object(services, (&raw mut key).cast(), self.description())?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let c = CompanyRef(object.cast());
        let mut count = get_struct_list_length(services, u32::MAX as usize)?;
        while count > 0 {
            count -= 1;
            let mut key: Vec<u8> = Vec::new();
            let status = sl_object(services, (&raw mut key).cast(), self.0.get());
            // The original's emplace before loading keeps a key that fails part-way.
            c.push_allow_list(key);
            status?;
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        self.load(services, object)
    }

    descriptions!(&ALLOW_LIST_DATA_DESC, &[]);
}

/// Original field order for `_company_desc`.
static COMPANY_SL_COMPAT: [SaveLoadCompat; 36] = [
    slc_var(b"name_2"),
    slc_var(b"name_1"),
    slc_var(b"name"),
    slc_var(b"president_name_1"),
    slc_var(b"president_name_2"),
    slc_var(b"president_name"),
    slc_var(b"face"),
    slc_var(b"money"),
    slc_var(b"current_loan"),
    slc_var(b"colour"),
    slc_var(b"money_fraction"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_58),
    slc_var(b"block_preview"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_94),
    slc_null(4, SaveLoadVersion::SLV_94, SaveLoadVersion::SLV_170),
    slc_var(b"location_of_HQ"),
    slc_var(b"last_build_coordinate"),
    slc_var(b"inaugurated_year"),
    slc_null(
        4,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"num_valid_stat_ent"),
    slc_var(b"months_of_bankruptcy"),
    slc_var(b"bankrupt_asked"),
    slc_var(b"bankrupt_timeout"),
    slc_var(b"bankrupt_value"),
    slc_var(b"yearly_expenses"),
    slc_var(b"is_ai"),
    slc_null(1, SaveLoadVersion::SLV_107, SaveLoadVersion::SLV_112),
    slc_null(1, SaveLoadVersion::SLV_4, SaveLoadVersion::SLV_100),
    slc_var(b"terraform_limit"),
    slc_var(b"clear_limit"),
    slc_var(b"tree_limit"),
    slc_var(b"settings"),
    slc_var(b"old_ai"),
    slc_var(b"cur_economy"),
    slc_var(b"old_economy"),
    slc_var(b"liveries"),
];

/// The strings of the company row being saved or loaded, which the row's table addresses: the
/// codec reads and writes them as `Vec<u8>`s, and the record holds none.
struct CompanyRow {
    /// `name` and `president_name`.
    names: StagedTexts<Company, 2>,
    /// `allow_list` of the savegames that hold it as a vector of strings.
    allow_list: Cell<Vec<Vec<u8>>>,
    /// `face.style_label`.
    face_style: Cell<Vec<u8>>,
}

impl CompanyRow {
    /// Empty strings.
    #[expect(unsafe_code, reason = "the addresses of a live record's members")]
    fn new() -> Self {
        Self {
            // SAFETY: Each member is addressed in a live record, with no reference formed.
            names: StagedTexts::new([
                |c| unsafe { &raw mut (*c).name },
                |c| unsafe { &raw mut (*c).president_name },
            ]),
            allow_list: Cell::new(Vec::new()),
            face_style: Cell::new(Vec::new()),
        }
    }

    /// `_company_desc`, over the company and this row's strings.
    fn description(&self) -> [SaveLoad; 43] {
        let [name, president_name] = self.names.addresses();
        [
            sle_var(b"name_2", offset_of!(Company, name_2), VarTypes::SLE_UINT32),
            sle_var(
                b"name_1",
                offset_of!(Company, name_1),
                VarTypes::SLE_STRINGID,
            ),
            sleg_condsstr(
                b"name",
                name,
                VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
                SaveLoadVersion::SLV_84,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_var(
                b"president_name_1",
                offset_of!(Company, president_name_1),
                VarTypes::SLE_STRINGID,
            ),
            sle_var(
                b"president_name_2",
                offset_of!(Company, president_name_2),
                VarTypes::SLE_UINT32,
            ),
            sleg_condsstr(
                b"president_name",
                president_name,
                VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
                SaveLoadVersion::SLV_84,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sleg_condvector(
                b"allow_list",
                self.allow_list.as_ptr().cast(),
                VarTypes::SLE_STR,
                SaveLoadVersion::SLV_COMPANY_ALLOW_LIST,
                SaveLoadVersion::SLV_COMPANY_ALLOW_LIST_V2,
            ),
            sleg_condstructlist(
                b"allow_list",
                &SL_ALLOW_LIST_DATA,
                SaveLoadVersion::SLV_COMPANY_ALLOW_LIST_V2,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_var(
                b"face",
                offset_of!(Company, face.bits),
                VarTypes::SLE_UINT32,
            ),
            sleg_condsstr(
                b"face_style",
                self.face_style.as_ptr(),
                VarTypes::SLE_STR,
                SaveLoadVersion::SLV_FACE_STYLES,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            /* money was changed to a 64 bit field in savegame version 1. */
            sle_condvar(
                b"money",
                offset_of!(Company, finances.money),
                VarTypes::SLE_VAR_I64.or(VarTypes::SLE_FILE_I32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_1,
            ),
            sle_condvar(
                b"money",
                offset_of!(Company, finances.money),
                VarTypes::SLE_INT64,
                SaveLoadVersion::SLV_1,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"current_loan",
                offset_of!(Company, finances.current_loan),
                VarTypes::SLE_VAR_I64.or(VarTypes::SLE_FILE_I32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_65,
            ),
            sle_condvar(
                b"current_loan",
                offset_of!(Company, finances.current_loan),
                VarTypes::SLE_INT64,
                SaveLoadVersion::SLV_65,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"max_loan",
                offset_of!(Company, finances.max_loan),
                VarTypes::SLE_INT64,
                SaveLoadVersion::SLV_MAX_LOAN_FOR_COMPANY,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_var(b"colour", offset_of!(Company, colour), VarTypes::SLE_UINT8),
            sle_var(
                b"money_fraction",
                offset_of!(Company, finances.money_fraction),
                VarTypes::SLE_UINT8,
            ),
            sle_var(
                b"block_preview",
                offset_of!(Company, finances.block_preview),
                VarTypes::SLE_UINT8,
            ),
            sle_condvar(
                b"location_of_HQ",
                offset_of!(Company, location_of_hq),
                VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_6,
            ),
            sle_condvar(
                b"location_of_HQ",
                offset_of!(Company, location_of_hq),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_6,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"last_build_coordinate",
                offset_of!(Company, last_build_coordinate),
                VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_6,
            ),
            sle_condvar(
                b"last_build_coordinate",
                offset_of!(Company, last_build_coordinate),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_6,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"inaugurated_year",
                offset_of!(Company, inaugurated_year),
                VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_I32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_31,
            ),
            sle_condvar(
                b"inaugurated_year",
                offset_of!(Company, inaugurated_year),
                VarTypes::SLE_INT32,
                SaveLoadVersion::SLV_31,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"inaugurated_year_calendar",
                offset_of!(Company, inaugurated_year_calendar),
                VarTypes::SLE_INT32,
                SaveLoadVersion::SLV_COMPANY_INAUGURATED_PERIOD_V2,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"num_valid_stat_ent",
                offset_of!(Company, finances.num_valid_stat_ent),
                VarTypes::SLE_UINT8,
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH,
            ),
            sle_var(
                b"months_of_bankruptcy",
                offset_of!(Company, finances.months_of_bankruptcy),
                VarTypes::SLE_UINT8,
            ),
            sle_condvar(
                b"bankrupt_asked",
                offset_of!(Company, finances.bankrupt_asked),
                VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_104,
            ),
            sle_condvar(
                b"bankrupt_asked",
                offset_of!(Company, finances.bankrupt_asked),
                VarTypes::SLE_UINT16,
                SaveLoadVersion::SLV_104,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_var(
                b"bankrupt_timeout",
                offset_of!(Company, finances.bankrupt_timeout),
                VarTypes::SLE_INT16,
            ),
            sle_condvar(
                b"bankrupt_value",
                offset_of!(Company, finances.bankrupt_value),
                VarTypes::SLE_VAR_I64.or(VarTypes::SLE_FILE_I32),
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_65,
            ),
            sle_condvar(
                b"bankrupt_value",
                offset_of!(Company, finances.bankrupt_value),
                VarTypes::SLE_INT64,
                SaveLoadVersion::SLV_65,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            /* yearly expenses was changed to 64-bit in savegame version 2. */
            sle_condarr(
                b"yearly_expenses",
                offset_of!(Company, finances.yearly_expenses),
                VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64),
                3 * 13,
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_2,
            ),
            sle_condarr(
                b"yearly_expenses",
                offset_of!(Company, finances.yearly_expenses),
                VarTypes::SLE_INT64,
                3 * 13,
                SaveLoadVersion::SLV_2,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"is_ai",
                offset_of!(Company, is_ai),
                VarTypes::SLE_BOOL,
                SaveLoadVersion::SLV_2,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"terraform_limit",
                offset_of!(Company, finances.terraform_limit),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_156,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"clear_limit",
                offset_of!(Company, finances.clear_limit),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_156,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"tree_limit",
                offset_of!(Company, finances.tree_limit),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_175,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sleg_struct(b"settings", &SL_COMPANY_SETTINGS),
            sleg_condstruct(
                b"old_ai",
                &SL_COMPANY_OLD_AI,
                SaveLoadVersion::SL_MIN_VERSION,
                SaveLoadVersion::SLV_107,
            ),
            sleg_struct(b"cur_economy", &SL_COMPANY_ECONOMY),
            sleg_structlist(b"old_economy", &SL_COMPANY_OLD_ECONOMY),
            sleg_condstructlist(
                b"liveries",
                &SL_COMPANY_LIVERIES,
                SaveLoadVersion::SLV_34,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
        ]
    }

    /// `SlObject(c, slt)` of a row being saved.
    fn save(&self, services: &OpenTTDSaveLoadServices, c: CompanyRef, slt: &[SaveLoad]) -> Status {
        self.face_style
            .set(c.edit_face(|face| face.label().to_vec()));
        self.names.save(services, c.record(), slt)
    }

    /// `SlObject(c, slt)` of a row being loaded: its strings go to the record, also when the
    /// row fails. A face style no table entry names leaves the label empty, for which
    /// `AfterLoadGame` finds no style either.
    fn load(&self, services: &OpenTTDSaveLoadServices, c: CompanyRef, slt: &[SaveLoad]) -> Status {
        let status = self.names.load(services, c.record(), slt);
        for key in self.allow_list.take() {
            c.push_allow_list(key);
        }
        let style = find_company_manager_face_label(&self.face_style.take());
        let label = style
            .and_then(get_company_manager_face_spec)
            .map_or(ByteSpan::EMPTY, |spec| ByteSpan::of(spec.label));
        c.edit_face(|face| face.style_label = label);
        status
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// One of `LoadCheckData::companies`: a company of the savegame being previewed.
    "OpenTTDLoadCheckCompany" ["company_record"] => pub struct LoadCheckCompany {
        /// The company's index in the savegame.
        pub index: u32,
        /// The company, which no company ID resolves to.
        pub company: Box<Company> => "OpenTTDCompanyRecord *",
    }
}

/// `LoadCheckData::companies`: company information, in ascending order of the index.
static LOAD_CHECK_COMPANIES: GameState<NativeVec<LoadCheckCompany>> =
    GameState::new(NativeVec::new());

/// `_load_check_data.companies`, for the savegame window; it stays valid until the next
/// preview or clear.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_check_companies() -> *const NativeVec<LoadCheckCompany> {
    LOAD_CHECK_COMPANIES.get()
}

/// `companies.clear()`, for `LoadCheckData::Clear`.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and clears the process-wide list"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_check_companies_clear() {
    // SAFETY: The game-state mutex serializes the list, and the window reads it afresh for
    // each drawing.
    unsafe { (*LOAD_CHECK_COMPANIES.get()).clear() };
}

/// `companies.count(index) == 0`, then `companies[index] = std::move(cprops)`: the first
/// company of an index stays.
#[expect(unsafe_code, reason = "extends the process-wide list")]
fn add_load_check_company(index: u32, company: Box<Company>) {
    // SAFETY: As `openttd_rust_load_check_companies_clear`.
    let companies = unsafe { &mut *LOAD_CHECK_COMPANIES.get() };
    if let Err(position) = companies.binary_search_by_key(&index, |c| c.index) {
        companies.insert(position, LoadCheckCompany { index, company });
    }
}

/// `new (CompanyID(index)) Company()`: the pool's two errors before the native allocation,
/// which cannot fail after them.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`CompanyID(index)` of the `int` array index"
)]
fn new_at(
    services: &OpenTTDSaveLoadServices,
    index: i32,
) -> Result<CompanyRef, OpenTTDRustSaveLoadStatus> {
    let s = crate::command_post::company(shared_services(services));
    let index = CompanyID::from_base(index as u8);
    if index >= CompanyID::End {
        return Err(corrupt(format!(
            "Company index {} out of range ({})",
            index.base(),
            CompanyID::End.base()
        )));
    }
    if crate::company_base::is_valid_id(s, index) {
        return Err(corrupt(format!(
            "Company index {} already in use",
            index.base()
        )));
    }
    let c = CompanyRef((s.allocate_company)(index, false));
    // The constructor's default, which the service's callers replace.
    c.set_name_1(STR_NULL);
    Ok(c)
}

/// `Company::Iterate()`.
fn companies(services: &OpenTTDSaveLoadServices) -> impl Iterator<Item = CompanyRef> {
    crate::company_base::iterate(shared_services(services), 0).map(CompanyRef)
}

/// Whether `name_1` is one of the string IDs a company name may have.
fn is_company_name(name_1: StringID) -> bool {
    is_inside_mm(
        name_1.base() as usize,
        SPECSTR_COMPANY_NAME_START.base() as usize,
        SPECSTR_COMPANY_NAME_END.base() as usize,
    ) || name_1 == STR_GAME_SAVELOAD_NOT_AVAILABLE
        || name_1 == STR_SV_UNNAMED
        || name_1 == SPECSTR_ANDCO_NAME
        || name_1 == SPECSTR_PRESIDENT_NAME
        || name_1 == SPECSTR_SILLY_NAME
}

/// `PLYRChunkHandler`.
pub(super) struct PlyrChunkHandler;

/// The chunk of the companies.
pub(super) static PLYR: PlyrChunkHandler = PlyrChunkHandler;

impl RustChunkHandler for PlyrChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"PLYR")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let row = CompanyRow::new();
        let description = row.description();
        sl_table_header(services, &description)?;

        for c in companies(services) {
            set_array_index(u32::from(c.index().base()));
            row.save(services, c, &description)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let row = CompanyRow::new();
        let slt = sl_compat_table_header(services, &row.description(), &COMPANY_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let c = new_at(services, index)?;
            row.load(services, c, &slt)?;
            set_company_colour(c.index(), c.colour());
        }
        Ok(())
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "the map's `uint` key of the `int` array index"
    )]
    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        let row = CompanyRow::new();
        let slt = sl_compat_table_header(services, &row.description(), &COMPANY_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let mut company: Box<Company> = Box::default();
            row.load(services, CompanyRef(&raw mut *company), &slt)?;

            /* We do not load old custom names */
            if version_before(SaveLoadVersion::SLV_84) {
                for name in [&mut company.name_1, &mut company.president_name_1] {
                    if get_string_tab(*name) == StringTab::TEXT_TAB_OLD_CUSTOM {
                        *name = STR_GAME_SAVELOAD_NOT_AVAILABLE;
                    }
                }
            }

            if company.name.is_empty() && !is_company_name(company.name_1) {
                company.name_1 = STR_GAME_SAVELOAD_NOT_AVAILABLE;
            }

            add_load_check_company(index as u32, company);
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let row = CompanyRow::new();
        let description = row.description();
        for c in companies(services) {
            sl_object(services, c.record().cast(), &description)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
