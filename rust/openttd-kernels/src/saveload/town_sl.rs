/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `saveload/town_sl.cpp`: the towns (`CITY`) and the `NewGRF` house mapping chunk.
//!
//! Contract: every entry runs on the codec's serialized thread. A town, its supplied cargo and
//! its storage list are reached between codec calls or through the addresses the tables hand the
//! codec; no borrow of one spans a codec call. The passenger and mail statistics of old savegames
//! are process-wide statics, as in the original.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condarr,
    sle_condrefvector, sle_condvar, sle_var, sleg_condsstr, sleg_condstructlist, sleg_condvar,
    sleg_structlist,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::newgrf_sl::NewGRFMappingChunkHandler;
use super::object::sl_object;
use super::staged_texts::StagedTexts;
use super::struct_vector::{load_items, save_vector};
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, set_array_index, set_struct_list_length, skip_bytes,
    version_before,
};
use crate::base_station_base::NUM_CARGO;
use crate::cargo_type::CargoType;
use crate::cargotype::TownAcceptanceEffect;
use crate::company_type::MAX_COMPANIES;
use crate::game_state::GameState;
use crate::history_type::{HISTORY_RECORDS, LAST_MONTH, THIS_MONTH};
use crate::industrytype::NativeVec;
use crate::math::is_inside_mm;
use crate::override_manager::house_mngr;
use crate::strings_func::get_string_tab;
use crate::strings_type::{SPECSTR_TOWNNAME_END, SPECSTR_TOWNNAME_START, StringID, StringTab};
use crate::tile_type::TileIndex;
use crate::town::record::{SuppliedCargo, SuppliedHistory, TOWN_POOL, Town};
use crate::town::{NUM_TAE, index};
use crate::town_type::{TownID, TransportedCargoStat};
use std::ffi::c_void;
use std::mem::offset_of;

/// The house mapping chunk.
pub(super) static HIDS: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"HIDS",
    mapping: house_mngr,
};

const MIN: SaveLoadVersion = SaveLoadVersion::SL_MIN_VERSION;
const MAX: SaveLoadVersion = SaveLoadVersion::SL_MAX_VERSION;

/// `&t->supplied` of the town `object`.
#[expect(unsafe_code, reason = "the address of a live record's field")]
fn supplied(object: *mut c_void) -> *mut NativeVec<SuppliedCargo> {
    // SAFETY: The module's contract: a live town; no reference is formed.
    unsafe { &raw mut (*object.cast::<Town>()).supplied }
}

/// `TransportedCargoStat<uint32_t>`, which only old savegames hold.
#[repr(C)]
#[derive(Default)]
struct OldSuppliedStat {
    /// Maximum amount last month
    old_max: u32,
    /// Maximum amount this month
    new_max: u32,
    /// Actually transported last month
    old_act: u32,
    /// Actually transported this month
    new_act: u32,
}

/// `SlTownOldSupplied`: the `supplied` struct list of a town before `SLV_TOWN_SUPPLY_HISTORY`.
struct SlTownOldSupplied {
    load_description: LoadDescription,
}
static SL_TOWN_OLD_SUPPLIED: SlTownOldSupplied = SlTownOldSupplied {
    load_description: LoadDescription::new(),
};

/// `SlTownOldSupplied::description`.
static SL_TOWN_OLD_SUPPLIED_DESC: [SaveLoad; 4] = [
    sle_condvar(
        b"old_max",
        offset_of!(OldSuppliedStat, old_max),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"new_max",
        offset_of!(OldSuppliedStat, new_max),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"old_act",
        offset_of!(OldSuppliedStat, old_act),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"new_act",
        offset_of!(OldSuppliedStat, new_act),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
];

/// `_town_supplied_sl_compat` and `_town_received_sl_compat`, which are equal.
static TRANSPORTED_CARGO_STAT_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"old_max"),
    slc_var(b"new_max"),
    slc_var(b"old_act"),
    slc_var(b"new_act"),
];

/// `SlTownOldSupplied::GetNumCargo`: get the number of cargoes used by this savegame version.
fn get_num_cargo(services: &OpenTTDSaveLoadServices) -> Result<usize, u8> {
    if version_before(SaveLoadVersion::SLV_EXTEND_CARGOTYPES) {
        return Ok(32);
    }
    if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
        return Ok(NUM_CARGO);
    }
    /* Read from the savegame how long the list is. */
    get_struct_list_length(services, NUM_CARGO)
}

/// `emplace_back(cargo)` with the two months' statistics of an old savegame.
#[expect(unsafe_code, reason = "appends to the loaded town's vector")]
pub(super) fn append_supplied(
    supplied: *mut NativeVec<SuppliedCargo>,
    cargo: CargoType,
    [this_month, last_month]: [SuppliedHistory; 2],
) {
    let mut s = SuppliedCargo::new(cargo);
    s.history[usize::from(LAST_MONTH)] = last_month;
    s.history[usize::from(THIS_MONTH)] = this_month;
    // SAFETY: The module's contract: the town being loaded; the borrow ends here.
    unsafe { (*supplied).push(s) };
}

impl StructHandler for SlTownOldSupplied {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<CargoType>(i) of an index below NUM_CARGO"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let num_cargo = get_num_cargo(services)?;
        for i in 0..num_cargo {
            let mut cargo_stat = OldSuppliedStat::default();
            sl_object(
                services,
                (&raw mut cargo_stat).cast(),
                self.load_description.get(),
            )?;

            /* Ignore empty statistics. */
            if cargo_stat.new_act == 0
                && cargo_stat.new_max == 0
                && cargo_stat.old_act == 0
                && cargo_stat.old_max == 0
            {
                continue;
            }

            append_supplied(
                supplied(object),
                CargoType::from_base(i as u8),
                [
                    SuppliedHistory {
                        production: cargo_stat.new_max,
                        transported: cargo_stat.new_act,
                    },
                    SuppliedHistory {
                        production: cargo_stat.old_max,
                        transported: cargo_stat.old_act,
                    },
                ],
            );
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_TOWN_OLD_SUPPLIED_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &TRANSPORTED_CARGO_STAT_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_TOWN_OLD_SUPPLIED.load_description
    }
}

/// `SlTownSuppliedHistory`: the `history` struct list of a supplied cargo.
struct SlTownSuppliedHistory {
    load_description: LoadDescription,
}
static SL_TOWN_SUPPLIED_HISTORY: SlTownSuppliedHistory = SlTownSuppliedHistory {
    load_description: LoadDescription::new(),
};

/// `SlTownSuppliedHistory::description`.
static SL_TOWN_SUPPLIED_HISTORY_DESC: [SaveLoad; 2] = [
    sle_var(
        b"production",
        offset_of!(SuppliedHistory, production),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"transported",
        offset_of!(SuppliedHistory, transported),
        VarTypes::SLE_UINT32,
    ),
];

/// `&p->history[h]` of the supplied cargo `object`.
fn supplied_history(object: *mut c_void, h: usize) -> *mut c_void {
    object
        .wrapping_byte_add(offset_of!(SuppliedCargo, history))
        .cast::<SuppliedHistory>()
        .wrapping_add(h)
        .cast()
}

impl StructHandler for SlTownSuppliedHistory {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        set_struct_list_length(services, HISTORY_RECORDS);

        for h in 0..HISTORY_RECORDS {
            sl_object(services, supplied_history(object, h), self.description())?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let mut len = get_struct_list_length(services, HISTORY_RECORDS)?;

        for h in 0..HISTORY_RECORDS {
            len = len.wrapping_sub(1);
            if len > HISTORY_RECORDS {
                break; // unsigned so wraps after hitting zero.
            }
            sl_object(
                services,
                supplied_history(object, h),
                self.load_description.get(),
            )?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_TOWN_SUPPLIED_HISTORY_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &[]
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_TOWN_SUPPLIED_HISTORY.load_description
    }
}

/// `SlTownSupplied`: the `supplied` struct list of a town.
struct SlTownSupplied {
    load_description: LoadDescription,
}
static SL_TOWN_SUPPLIED: SlTownSupplied = SlTownSupplied {
    load_description: LoadDescription::new(),
};

/// `SlTownSupplied::description`.
static SL_TOWN_SUPPLIED_DESC: [SaveLoad; 2] = [
    sle_var(
        b"cargo",
        offset_of!(SuppliedCargo, cargo),
        VarTypes::SLE_UINT8,
    ),
    sleg_structlist(b"history", &SL_TOWN_SUPPLIED_HISTORY),
];

impl StructHandler for SlTownSupplied {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_vector(services, supplied(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        /* The original reserves nothing for the length, which only the data bounds. */
        for _ in 0..get_struct_list_length(services, u32::MAX as usize)? {
            load_items(
                services,
                supplied(object),
                1,
                || SuppliedCargo::new(CargoType::INVALID_CARGO),
                self.load_description.get(),
            )?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_TOWN_SUPPLIED_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &[]
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_TOWN_SUPPLIED.load_description
    }
}

/// `SlTownReceived`: the `received` struct list of a town.
struct SlTownReceived {
    load_description: LoadDescription,
}
static SL_TOWN_RECEIVED: SlTownReceived = SlTownReceived {
    load_description: LoadDescription::new(),
};

/// `SlTownReceived::description`.
static SL_TOWN_RECEIVED_DESC: [SaveLoad; 4] = [
    sle_condvar(
        b"old_max",
        offset_of!(TransportedCargoStat, old_max),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"new_max",
        offset_of!(TransportedCargoStat, new_max),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"old_act",
        offset_of!(TransportedCargoStat, old_act),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
    sle_condvar(
        b"new_act",
        offset_of!(TransportedCargoStat, new_act),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_165,
        MAX,
    ),
];

/// The offset of `received[effect]` in a town.
const fn received_offset(effect: usize) -> usize {
    offset_of!(Town, received) + effect * size_of::<TransportedCargoStat>()
}

impl StructHandler for SlTownReceived {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        set_struct_list_length(services, NUM_TAE);
        for i in 0..NUM_TAE {
            sl_object(
                services,
                object.wrapping_byte_add(received_offset(i)),
                self.description(),
            )?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        const TAE_END: usize = TownAcceptanceEffect::TAE_END.to_underlying() as usize;
        let length = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            TAE_END
        } else {
            get_struct_list_length(services, TAE_END)?
        };
        for i in 0..length {
            sl_object(
                services,
                object.wrapping_byte_add(received_offset(i)),
                self.load_description.get(),
            )?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_TOWN_RECEIVED_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &TRANSPORTED_CARGO_STAT_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_TOWN_RECEIVED.load_description
    }
}

/// `SlTownAcceptanceMatrix`: the `acceptance_matrix` struct list of a town.
struct SlTownAcceptanceMatrix {
    load_description: LoadDescription,
}
static SL_TOWN_ACCEPTANCE_MATRIX: SlTownAcceptanceMatrix = SlTownAcceptanceMatrix {
    load_description: LoadDescription::new(),
};

/// `AcceptanceMatrix`: compatibility struct with just enough of `TileMatrix` to facilitate
/// loading.
#[repr(C)]
struct AcceptanceMatrix {
    /// `area.tile`.
    tile: TileIndex,
    /// `area.w`.
    w: u16,
    /// `area.h`.
    h: u16,
}
impl AcceptanceMatrix {
    const GRID: u32 = 4;
}

/// `SlTownAcceptanceMatrix::description`.
static SL_TOWN_ACCEPTANCE_MATRIX_DESC: [SaveLoad; 3] = [
    sle_var(
        b"area.tile",
        offset_of!(AcceptanceMatrix, tile),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"area.w",
        offset_of!(AcceptanceMatrix, w),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"area.h",
        offset_of!(AcceptanceMatrix, h),
        VarTypes::SLE_UINT16,
    ),
];

/// `_town_acceptance_matrix_sl_compat`.
static TOWN_ACCEPTANCE_MATRIX_SL_COMPAT: [SaveLoadCompat; 3] = [
    slc_var(b"area.tile"),
    slc_var(b"area.w"),
    slc_var(b"area.h"),
];

impl StructHandler for SlTownAcceptanceMatrix {
    fn load(&self, services: &OpenTTDSaveLoadServices, _object: *mut c_void) -> Status {
        /* Discard now unused acceptance matrix. */
        let mut dummy = AcceptanceMatrix {
            tile: TileIndex::INVALID_TILE,
            w: 0,
            h: 0,
        };
        sl_object(
            services,
            (&raw mut dummy).cast(),
            self.load_description.get(),
        )?;
        if dummy.w != 0 {
            let arr_len = u32::from(dummy.w) / AcceptanceMatrix::GRID * u32::from(dummy.h)
                / AcceptanceMatrix::GRID;
            skip_bytes(services, (4 * arr_len) as usize)?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_TOWN_ACCEPTANCE_MATRIX_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &TOWN_ACCEPTANCE_MATRIX_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_TOWN_ACCEPTANCE_MATRIX.load_description
    }
}

/// `_old_pass_supplied` and `_old_mail_supplied`, each by month.
#[derive(Clone, Copy)]
struct OldSupplied {
    pass: [SuppliedHistory; 2],
    mail: [SuppliedHistory; 2],
}

/// The statistics of the row before `SLV_165` being loaded.
static OLD_SUPPLIED: GameState<OldSupplied> = GameState::new(OldSupplied {
    pass: [SuppliedHistory {
        production: 0,
        transported: 0,
    }; 2],
    mail: [SuppliedHistory {
        production: 0,
        transported: 0,
    }; 2],
});

/// The rows of the passenger and mail statistics of old savegames.
fn old_supplied_desc() -> Vec<SaveLoad> {
    const THIS: usize = THIS_MONTH as usize;
    const LAST: usize = LAST_MONTH as usize;
    let month = |field: usize, month: usize| field + month * size_of::<SuppliedHistory>();
    let pass = |m: usize| month(offset_of!(OldSupplied, pass), m);
    let mail = |m: usize| month(offset_of!(OldSupplied, mail), m);
    let production = offset_of!(SuppliedHistory, production);
    let transported = offset_of!(SuppliedHistory, transported);

    /* Slots 0 and 2 are passengers and mail respectively for old saves. */
    [
        (
            &b"supplied[CT_PASSENGERS].old_max"[..],
            pass(LAST) + production,
        ),
        (b"supplied[CT_MAIL].old_max", mail(LAST) + production),
        (b"supplied[CT_PASSENGERS].new_max", pass(THIS) + production),
        (b"supplied[CT_MAIL].new_max", mail(THIS) + production),
        (b"supplied[CT_PASSENGERS].old_act", pass(LAST) + transported),
        (b"supplied[CT_MAIL].old_act", mail(LAST) + transported),
        (b"supplied[CT_PASSENGERS].new_act", pass(THIS) + transported),
        (b"supplied[CT_MAIL].new_act", mail(THIS) + transported),
    ]
    .into_iter()
    .flat_map(|(name, offset)| {
        let address = OLD_SUPPLIED
            .get()
            .cast::<c_void>()
            .wrapping_byte_add(offset);
        [
            sleg_condvar(
                name,
                address,
                VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
                MIN,
                SaveLoadVersion::SLV_9,
            ),
            sleg_condvar(
                name,
                address,
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_9,
                SaveLoadVersion::SLV_165,
            ),
        ]
    })
    .collect()
}

/// The rows of `_town_desc` from `flags` to `unwanted`.
fn companies_desc() -> [SaveLoad; 9] {
    const ALL: u16 = MAX_COMPANIES as u16;
    [
        sle_var(b"flags", offset_of!(Town, flags), VarTypes::SLE_UINT8),
        sle_condvar(
            b"statues",
            offset_of!(Town, statues),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            MIN,
            SaveLoadVersion::SLV_104,
        ),
        sle_condvar(
            b"statues",
            offset_of!(Town, statues),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_104,
            MAX,
        ),
        sle_condvar(
            b"have_ratings",
            offset_of!(Town, have_ratings),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            MIN,
            SaveLoadVersion::SLV_104,
        ),
        sle_condvar(
            b"have_ratings",
            offset_of!(Town, have_ratings),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_104,
            MAX,
        ),
        sle_condarr(
            b"ratings",
            offset_of!(Town, ratings),
            VarTypes::SLE_INT16,
            8,
            MIN,
            SaveLoadVersion::SLV_104,
        ),
        sle_condarr(
            b"ratings",
            offset_of!(Town, ratings),
            VarTypes::SLE_INT16,
            ALL,
            SaveLoadVersion::SLV_104,
            MAX,
        ),
        sle_condarr(
            b"unwanted",
            offset_of!(Town, unwanted),
            VarTypes::SLE_INT8,
            8,
            SaveLoadVersion::SLV_4,
            SaveLoadVersion::SLV_104,
        ),
        sle_condarr(
            b"unwanted",
            offset_of!(Town, unwanted),
            VarTypes::SLE_INT8,
            ALL,
            SaveLoadVersion::SLV_104,
            MAX,
        ),
    ]
}

/// The rows of `_town_desc` of the cargo received by old savegames.
fn old_received_desc() -> [SaveLoad; 4] {
    const FOOD: usize = received_offset(TownAcceptanceEffect::TAE_FOOD.to_underlying() as usize);
    const WATER: usize = received_offset(TownAcceptanceEffect::TAE_WATER.to_underlying() as usize);
    const OLD: usize = offset_of!(TransportedCargoStat, old_act);
    const NEW: usize = offset_of!(TransportedCargoStat, new_act);
    [
        (&b"received[TE_FOOD].old_act"[..], FOOD + OLD),
        (b"received[TE_WATER].old_act", WATER + OLD),
        (b"received[TE_FOOD].new_act", FOOD + NEW),
        (b"received[TE_WATER].new_act", WATER + NEW),
    ]
    .map(|(name, offset)| {
        sle_condvar(
            name,
            offset,
            VarTypes::SLE_UINT16,
            MIN,
            SaveLoadVersion::SLV_165,
        )
    })
}

/// The rows of `_town_desc` from `time_until_rebuild` to `valid_history`.
fn growth_desc() -> [SaveLoad; 14] {
    [
        sle_condvar(
            b"time_until_rebuild",
            offset_of!(Town, time_until_rebuild),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            MIN,
            SaveLoadVersion::SLV_54,
        ),
        sle_condvar(
            b"time_until_rebuild",
            offset_of!(Town, time_until_rebuild),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_54,
            MAX,
        ),
        sle_condvar(
            b"grow_counter",
            offset_of!(Town, grow_counter),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            MIN,
            SaveLoadVersion::SLV_54,
        ),
        sle_condvar(
            b"grow_counter",
            offset_of!(Town, grow_counter),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_54,
            MAX,
        ),
        sle_condvar(
            b"growth_rate",
            offset_of!(Town, growth_rate),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_I16),
            MIN,
            SaveLoadVersion::SLV_54,
        ),
        sle_condvar(
            b"growth_rate",
            offset_of!(Town, growth_rate),
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_U16),
            SaveLoadVersion::SLV_54,
            SaveLoadVersion::SLV_165,
        ),
        sle_condvar(
            b"growth_rate",
            offset_of!(Town, growth_rate),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_165,
            MAX,
        ),
        sle_var(
            b"fund_buildings_months",
            offset_of!(Town, fund_buildings_months),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"road_build_months",
            offset_of!(Town, road_build_months),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"exclusivity",
            offset_of!(Town, exclusivity),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_2,
            MAX,
        ),
        sle_condvar(
            b"exclusive_counter",
            offset_of!(Town, exclusive_counter),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_2,
            MAX,
        ),
        sle_condvar(
            b"larger_town",
            offset_of!(Town, larger_town),
            VarTypes::SLE_BOOL,
            SaveLoadVersion::SLV_56,
            MAX,
        ),
        sle_condvar(
            b"layout",
            offset_of!(Town, layout),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_113,
            MAX,
        ),
        sle_condvar(
            b"valid_history",
            offset_of!(Town, valid_history),
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_TOWN_SUPPLY_HISTORY,
            MAX,
        ),
    ]
}

/// The rows of `_town_desc` from `psa_list` to its end.
fn lists_desc() -> [SaveLoad; 5] {
    [
        sle_condrefvector(
            b"psa_list",
            offset_of!(Town, psa_list),
            SLRefType::REF_STORAGE,
            SaveLoadVersion::SLV_161,
            MAX,
        ),
        sleg_condstructlist(
            b"supplied",
            &SL_TOWN_OLD_SUPPLIED,
            SaveLoadVersion::SLV_165,
            SaveLoadVersion::SLV_TOWN_SUPPLY_HISTORY,
        ),
        sleg_condstructlist(
            b"supplied",
            &SL_TOWN_SUPPLIED,
            SaveLoadVersion::SLV_TOWN_SUPPLY_HISTORY,
            MAX,
        ),
        sleg_condstructlist(
            b"received",
            &SL_TOWN_RECEIVED,
            SaveLoadVersion::SLV_165,
            MAX,
        ),
        sleg_condstructlist(
            b"acceptance_matrix",
            &SL_TOWN_ACCEPTANCE_MATRIX,
            SaveLoadVersion::SLV_166,
            SaveLoadVersion::SLV_REMOVE_TOWN_CARGO_CACHE,
        ),
    ]
}

/// `_town_desc`, with the name and the text at the row's staging.
fn town_desc([name, text]: [*mut Vec<u8>; 2]) -> Vec<SaveLoad> {
    let string = VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL);
    let mut desc = vec![
        sle_condvar(
            b"xy",
            offset_of!(Town, xy),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            MIN,
            SaveLoadVersion::SLV_6,
        ),
        sle_condvar(
            b"xy",
            offset_of!(Town, xy),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            MAX,
        ),
        sle_condvar(
            b"townnamegrfid",
            offset_of!(Town, townnamegrfid),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_66,
            MAX,
        ),
        sle_var(
            b"townnametype",
            offset_of!(Town, townnametype),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"townnameparts",
            offset_of!(Town, townnameparts),
            VarTypes::SLE_UINT32,
        ),
        sleg_condsstr(b"name", name, string, SaveLoadVersion::SLV_84, MAX),
    ];
    desc.extend(companies_desc());
    desc.extend(old_supplied_desc());
    desc.extend(old_received_desc());
    desc.push(sle_condarr(
        b"goal",
        offset_of!(Town, goal),
        VarTypes::SLE_UINT32,
        NUM_TAE as u16,
        SaveLoadVersion::SLV_165,
        MAX,
    ));
    desc.push(sleg_condsstr(
        b"text",
        text,
        string,
        SaveLoadVersion::SLV_168,
        MAX,
    ));
    desc.extend(growth_desc());
    desc.extend(lists_desc());
    desc
}

/// `_town_sl_compat`: original field order for `_town_desc`.
static TOWN_SL_COMPAT: [SaveLoadCompat; 45] = [
    slc_var(b"xy"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_3),
    slc_null(4, SaveLoadVersion::SLV_3, SaveLoadVersion::SLV_85),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_92),
    slc_var(b"townnamegrfid"),
    slc_var(b"townnametype"),
    slc_var(b"townnameparts"),
    slc_var(b"name"),
    slc_var(b"flags"),
    slc_var(b"statues"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_2),
    slc_var(b"have_ratings"),
    slc_var(b"ratings"),
    slc_var(b"unwanted"),
    slc_var(b"supplied[CT_PASSENGERS].old_max"),
    slc_var(b"supplied[CT_MAIL].old_max"),
    slc_var(b"supplied[CT_PASSENGERS].new_max"),
    slc_var(b"supplied[CT_MAIL].new_max"),
    slc_var(b"supplied[CT_PASSENGERS].old_act"),
    slc_var(b"supplied[CT_MAIL].old_act"),
    slc_var(b"supplied[CT_PASSENGERS].new_act"),
    slc_var(b"supplied[CT_MAIL].new_act"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_164),
    slc_var(b"received[TE_FOOD].old_act"),
    slc_var(b"received[TE_WATER].old_act"),
    slc_var(b"received[TE_FOOD].new_act"),
    slc_var(b"received[TE_WATER].new_act"),
    slc_var(b"goal"),
    slc_var(b"text"),
    slc_var(b"time_until_rebuild"),
    slc_var(b"grow_counter"),
    slc_var(b"growth_rate"),
    slc_var(b"fund_buildings_months"),
    slc_var(b"road_build_months"),
    slc_var(b"exclusivity"),
    slc_var(b"exclusive_counter"),
    slc_var(b"larger_town"),
    slc_var(b"layout"),
    slc_var(b"psa_list"),
    slc_null(
        4,
        SaveLoadVersion::SLV_166,
        SaveLoadVersion::SLV_EXTEND_CARGOTYPES,
    ),
    slc_null(
        8,
        SaveLoadVersion::SLV_EXTEND_CARGOTYPES,
        SaveLoadVersion::SLV_REMOVE_TOWN_CARGO_CACHE,
    ),
    slc_null(
        30,
        SaveLoadVersion::SLV_2,
        SaveLoadVersion::SLV_REMOVE_TOWN_CARGO_CACHE,
    ),
    slc_var(b"supplied"),
    slc_var(b"received"),
    slc_var(b"acceptance_matrix"),
];

/// The name and the text of a `Town`.
fn town_texts() -> StagedTexts<Town, 2> {
    #[expect(unsafe_code, reason = "the address of a live record's field")]
    fn name(t: *mut Town) -> *mut NativeVec<u8> {
        // SAFETY: A live town; no reference is formed.
        unsafe { &raw mut (*t).name }
    }
    #[expect(unsafe_code, reason = "the address of a live record's field")]
    fn text(t: *mut Town) -> *mut NativeVec<u8> {
        // SAFETY: A live town; no reference is formed.
        unsafe { &raw mut (*t).text }
    }
    StagedTexts::new([name, text])
}

/// Whether the loaded town `t` names no generator: neither a `NewGRF`'s, a built-in one nor an
/// old custom name.
#[expect(unsafe_code, reason = "reads the loaded town")]
fn has_invalid_name_generator(t: *const Town) -> bool {
    // SAFETY: The module's contract: the town being loaded; two field-sized reads.
    let (grfid, r#type) = unsafe { ((*t).townnamegrfid, (*t).townnametype) };
    grfid == 0
        && !is_inside_mm(
            usize::from(r#type),
            SPECSTR_TOWNNAME_START.base() as usize,
            SPECSTR_TOWNNAME_END.base() as usize,
        )
        && get_string_tab(StringID::from_base(u32::from(r#type))) != StringTab::TEXT_TAB_OLD_CUSTOM
}

/// `CITYChunkHandler`.
pub(super) struct CityChunkHandler;

/// The chunk of the towns.
pub(super) static CITY: CityChunkHandler = CityChunkHandler;

impl RustChunkHandler for CityChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CITY")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = town_texts();
        let description = town_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for t in TOWN_POOL.iter() {
            set_array_index(u32::from(index(t).base()));
            texts.save(services, t, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "TownID(index) converts the int to uint16_t"
    )]
    #[expect(unsafe_code, reason = "fills the loaded towns in place")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = town_texts();
        let description = town_desc(texts.addresses());
        let slt = sl_compat_table_header(services, &description, &TOWN_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let t = TOWN_POOL
                .allocate_at(TownID::from_base(index as u16), |index| {
                    Town::new(index, TileIndex::INVALID_TILE)
                })
                .map_err(corrupt)?;
            texts.load(services, t, &slt)?;

            if version_before(SaveLoadVersion::SLV_165) {
                /* Passengers and mail were always treated as slots 0 and 2 in older saves. */
                // SAFETY: The module's contract: one copy of the codec thread's static.
                let old = unsafe { *OLD_SUPPLIED.get() };
                append_supplied(supplied(t.cast()), CargoType::from_base(0), old.pass);
                append_supplied(supplied(t.cast()), CargoType::from_base(2), old.mail);
            }

            if version_before(SaveLoadVersion::SLV_TOWN_SUPPLY_HISTORY) {
                // SAFETY: The module's contract: the town being loaded; one field-sized store.
                unsafe { (*t).valid_history = 1 << LAST_MONTH };
            }

            if has_invalid_name_generator(t) {
                return Err(corrupt("Invalid town name generator"));
            }
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        if version_before(SaveLoadVersion::SLV_161) {
            return Ok(());
        }

        let texts = town_texts();
        let description = town_desc(texts.addresses());
        for t in TOWN_POOL.iter() {
            sl_object(services, t.cast(), &description)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
