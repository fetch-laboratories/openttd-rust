/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `saveload/industry_sl.cpp`: the industries (`INDY`), the
//! `NewGRF` mapping chunks and the industry builder's data (`IBLD` and `ITBL`).
//!
//! Contract: every entry runs on the codec's serialized thread. An industry and its slots are
//! reached between codec calls or through the addresses the tables hand the codec; no borrow of
//! one spans a codec call. The staged arrays of old savegames are process-wide statics, as in the
//! original.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condref,
    sle_condvar, sle_ref, sle_var, sleg_condarr, sleg_condsstr, sleg_condstructlist, sleg_condvar,
    sleg_structlist, sleg_var,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::newgrf_sl::NewGRFMappingChunkHandler;
use super::object::sl_object;
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, set_array_index, set_struct_list_length,
    shared_services, version_before,
};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::game_state::GameState;
use crate::history_type::{HISTORY_RECORDS, HistoryData, LAST_MONTH, THIS_MONTH, ValidHistoryMask};
use crate::industry::{
    AcceptedCargo, AcceptedHistory, BuildFields, INDUSTRY_POOL, Industry, ProducedCargo,
    ProducedHistory, industry_index, industry_registry_insert, industry_type,
    industry_type_build_data, reset_industry_type_build_data, wanted_inds,
};
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryID, IndustryType,
};
use crate::industrytype::NativeVec;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_storage::PersistentStorageRef;
use crate::override_manager::{industile_mngr, industry_mngr};
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use crate::timer_game_economy::EconomyDate;
use std::ffi::c_void;
use std::mem::offset_of;

/// The industry mapping chunk.
pub(super) static IIDS: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"IIDS",
    mapping: industry_mngr,
};

/// The industry tile mapping chunk.
pub(super) static TIDS: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"TIDS",
    mapping: industile_mngr,
};

/// Old array structures of the savegames before `SLV_INDUSTRY_CARGO_REORGANISE`:
/// `SlIndustryAccepted`'s and `SlIndustryProduced`'s static arrays.
struct OldStructure {
    accepted_cargo: [CargoType; INDUSTRY_NUM_INPUTS],
    accepted_waiting: [u16; INDUSTRY_NUM_INPUTS],
    last_accepted: [EconomyDate; INDUSTRY_NUM_INPUTS],
    produced_cargo: [CargoType; INDUSTRY_NUM_OUTPUTS],
    produced_waiting: [u16; INDUSTRY_NUM_OUTPUTS],
    rate: [u8; INDUSTRY_NUM_OUTPUTS],
    this_month_production: [u16; INDUSTRY_NUM_OUTPUTS],
    this_month_transported: [u16; INDUSTRY_NUM_OUTPUTS],
    last_month_production: [u16; INDUSTRY_NUM_OUTPUTS],
    last_month_transported: [u16; INDUSTRY_NUM_OUTPUTS],
}

/// The staged arrays, which rows that lack a field leave as the row before them set it.
static OLD: GameState<OldStructure> = GameState::new(OldStructure {
    accepted_cargo: [CargoType::from_base(0); INDUSTRY_NUM_INPUTS],
    accepted_waiting: [0; INDUSTRY_NUM_INPUTS],
    last_accepted: [EconomyDate::from_base(0); INDUSTRY_NUM_INPUTS],
    produced_cargo: [CargoType::from_base(0); INDUSTRY_NUM_OUTPUTS],
    produced_waiting: [0; INDUSTRY_NUM_OUTPUTS],
    rate: [0; INDUSTRY_NUM_OUTPUTS],
    this_month_production: [0; INDUSTRY_NUM_OUTPUTS],
    this_month_transported: [0; INDUSTRY_NUM_OUTPUTS],
    last_month_production: [0; INDUSTRY_NUM_OUTPUTS],
    last_month_transported: [0; INDUSTRY_NUM_OUTPUTS],
});

/// `_old_ind_persistent_storage.storage`.
static OLD_IND_PERSISTENT_STORAGE: GameState<[i32; 16]> = GameState::new([0; 16]);

impl OldStructure {
    /// `SlIndustryAccepted::ResetOldStructure` and `SlIndustryProduced::ResetOldStructure`. The
    /// latter clears `old_this_month_production` twice and never `old_last_month_transported`.
    fn reset(&mut self) {
        self.accepted_cargo.fill(CargoType::INVALID_CARGO);
        self.accepted_waiting.fill(0);
        self.last_accepted.fill(EconomyDate::from_base(0));

        self.produced_cargo.fill(CargoType::INVALID_CARGO);
        self.produced_waiting.fill(0);
        self.rate.fill(0);
        self.this_month_production.fill(0);
        self.this_month_transported.fill(0);
        self.last_month_production.fill(0);
    }
}

/// The address of a staged array, for the table.
macro_rules! old {
    ($field:ident) => {
        OLD.get()
            .cast::<u8>()
            .wrapping_add(offset_of!(OldStructure, $field))
            .cast::<c_void>()
    };
}

/// `SlIndustryAcceptedHistory`: the `history` struct list of an accepted cargo.
struct SlIndustryAcceptedHistory {
    load_description: LoadDescription,
}
static SL_INDUSTRY_ACCEPTED_HISTORY: SlIndustryAcceptedHistory = SlIndustryAcceptedHistory {
    load_description: LoadDescription::new(),
};

/// `SlIndustryAcceptedHistory::description`.
static SL_INDUSTRY_ACCEPTED_HISTORY_DESC: [SaveLoad; 2] = [
    sle_var(
        b"accepted",
        offset_of!(AcceptedHistory, accepted),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"waiting",
        offset_of!(AcceptedHistory, waiting),
        VarTypes::SLE_UINT16,
    ),
];

/// `_industry_produced_history_sl_compat`, which both histories name.
static INDUSTRY_PRODUCED_HISTORY_SL_COMPAT: [SaveLoadCompat; 2] =
    [slc_var(b"production"), slc_var(b"transported")];

/// The body of both histories' `Save`, over the live records at `history`.
fn save_history<T>(
    services: &OpenTTDSaveLoadServices,
    history: *mut HistoryData<T>,
    description: &[SaveLoad],
) -> Status {
    set_struct_list_length(services, HISTORY_RECORDS);
    for h in 0..HISTORY_RECORDS {
        sl_object(
            services,
            history.cast::<T>().wrapping_add(h).cast(),
            description,
        )?;
    }
    Ok(())
}

/// The loop of both histories' `Load`, over the live records at `history`.
fn load_history<T>(
    services: &OpenTTDSaveLoadServices,
    history: *mut HistoryData<T>,
    mut len: usize,
    description: &[SaveLoad],
) -> Status {
    for h in 0..HISTORY_RECORDS {
        len = len.wrapping_sub(1);
        if len > HISTORY_RECORDS {
            break; // unsigned so wraps after hitting zero.
        }
        sl_object(
            services,
            history.cast::<T>().wrapping_add(h).cast(),
            description,
        )?;
    }
    Ok(())
}

impl StructHandler for SlIndustryAcceptedHistory {
    #[expect(unsafe_code, reason = "reads the saved slot in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        // SAFETY: The module's contract: the slot being saved; two field-sized reads.
        let (cargo, history) = unsafe {
            let a = object.cast::<AcceptedCargo>();
            ((*a).cargo, (*a).history)
        };
        if !is_valid_cargo_type(cargo) || history.is_null() {
            /* Don't save any history if cargo slot isn't used. */
            set_struct_list_length(services, 0);
            return Ok(());
        }
        save_history(services, history, self.description())
    }

    #[expect(unsafe_code, reason = "makes the loaded slot's history")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let len = get_struct_list_length(services, u32::MAX as usize)?;
        if len == 0 {
            return Ok(());
        }

        // SAFETY: The module's contract: the slot being loaded; the borrow ends here.
        let history = unsafe { (*object.cast::<AcceptedCargo>()).get_or_create_history() };
        load_history(services, history, len, self.load_description.get())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_INDUSTRY_ACCEPTED_HISTORY_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &INDUSTRY_PRODUCED_HISTORY_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_INDUSTRY_ACCEPTED_HISTORY.load_description
    }
}

/// `SlIndustryProducedHistory`: the `history` struct list of a produced cargo.
struct SlIndustryProducedHistory {
    load_description: LoadDescription,
}
static SL_INDUSTRY_PRODUCED_HISTORY: SlIndustryProducedHistory = SlIndustryProducedHistory {
    load_description: LoadDescription::new(),
};

/// `SlIndustryProducedHistory::description`.
static SL_INDUSTRY_PRODUCED_HISTORY_DESC: [SaveLoad; 2] = [
    sle_var(
        b"production",
        offset_of!(ProducedHistory, production),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"transported",
        offset_of!(ProducedHistory, transported),
        VarTypes::SLE_UINT16,
    ),
];

/// `&p->history` of the produced slot `object`.
#[expect(unsafe_code, reason = "the address of a live slot's field")]
fn produced_history(object: *mut c_void) -> *mut HistoryData<ProducedHistory> {
    // SAFETY: The module's contract: a live slot; no reference is formed.
    unsafe { &raw mut (*object.cast::<ProducedCargo>()).history }
}

impl StructHandler for SlIndustryProducedHistory {
    #[expect(unsafe_code, reason = "reads the saved slot in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        // SAFETY: The module's contract: the slot being saved; one field-sized read.
        if !is_valid_cargo_type(unsafe { (*object.cast::<ProducedCargo>()).cargo }) {
            /* Don't save any history if cargo slot isn't used. */
            set_struct_list_length(services, 0);
            return Ok(());
        }
        save_history(services, produced_history(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let len = get_struct_list_length(services, HISTORY_RECORDS)?;
        load_history(
            services,
            produced_history(object),
            len,
            self.load_description.get(),
        )
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_INDUSTRY_PRODUCED_HISTORY_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &INDUSTRY_PRODUCED_HISTORY_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_INDUSTRY_PRODUCED_HISTORY.load_description
    }
}

/// `VectorSaveLoadHandler::Save` of the live slots at `vector`.
#[expect(unsafe_code, reason = "walks the saved industry's slots in place")]
fn save_vector<T>(
    services: &OpenTTDSaveLoadServices,
    vector: *const NativeVec<T>,
    description: &[SaveLoad],
) -> Status {
    // SAFETY: The module's contract: the industry being saved, whose slots nothing changes while
    // it is saved.
    let (items, length) = unsafe { NativeVec::raw_parts(vector) };
    set_struct_list_length(services, length);
    for i in 0..length {
        sl_object(
            services,
            items.wrapping_add(i).cast_mut().cast(),
            description,
        )?;
    }
    Ok(())
}

/// `VectorSaveLoadHandler::Load` into the live slots at `vector`, of at most `max_length`
/// elements, each made by `make`.
#[expect(unsafe_code, reason = "appends to the loaded industry's slots")]
fn load_vector<T>(
    services: &OpenTTDSaveLoadServices,
    vector: *mut NativeVec<T>,
    max_length: usize,
    make: impl Fn() -> T,
    description: &[SaveLoad],
) -> Status {
    let count = get_struct_list_length(services, max_length)?;

    // SAFETY: The module's contract: the industry being loaded; each borrow ends before the
    // codec loads the new slot in place.
    unsafe { (*vector).reserve(count) };
    for _ in 0..count {
        // SAFETY: As above.
        let item = unsafe {
            let vector = &mut *vector;
            vector.push(make());
            vector.as_mut_ptr().wrapping_add(vector.len() - 1)
        };
        sl_object(services, item.cast(), description)?;
    }
    Ok(())
}

/// `SlIndustryAccepted`: the `accepted` struct list of an industry.
struct SlIndustryAccepted {
    load_description: LoadDescription,
}
static SL_INDUSTRY_ACCEPTED: SlIndustryAccepted = SlIndustryAccepted {
    load_description: LoadDescription::new(),
};

/// `SlIndustryAccepted::description`.
static SL_INDUSTRY_ACCEPTED_DESC: [SaveLoad; 5] = [
    sle_var(
        b"cargo",
        offset_of!(AcceptedCargo, cargo),
        VarTypes::SLE_UINT8,
    ),
    sle_var(
        b"waiting",
        offset_of!(AcceptedCargo, waiting),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"last_accepted",
        offset_of!(AcceptedCargo, last_accepted),
        VarTypes::SLE_INT32,
    ),
    sle_condvar(
        b"accumulated_waiting",
        offset_of!(AcceptedCargo, accumulated_waiting),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_INDUSTRY_ACCEPTED_HISTORY,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_condstructlist(
        b"history",
        &SL_INDUSTRY_ACCEPTED_HISTORY,
        SaveLoadVersion::SLV_INDUSTRY_ACCEPTED_HISTORY,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `_industry_accepts_sl_compat`.
static INDUSTRY_ACCEPTS_SL_COMPAT: [SaveLoadCompat; 3] = [
    slc_var(b"cargo"),
    slc_var(b"waiting"),
    slc_var(b"last_accepted"),
];

/// `&i->accepted` of the industry `object`.
#[expect(unsafe_code, reason = "the address of a live record's field")]
fn accepted(object: *mut c_void) -> *mut NativeVec<AcceptedCargo> {
    // SAFETY: The module's contract: a live industry; no reference is formed.
    unsafe { &raw mut (*object.cast::<Industry>()).accepted }
}

impl StructHandler for SlIndustryAccepted {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_vector(services, accepted(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        load_vector(
            services,
            accepted(object),
            INDUSTRY_NUM_INPUTS,
            || AcceptedCargo::new(CargoType::from_base(0)),
            self.load_description.get(),
        )
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_INDUSTRY_ACCEPTED_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &INDUSTRY_ACCEPTS_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_INDUSTRY_ACCEPTED.load_description
    }
}

/// `SlIndustryProduced`: the `produced` struct list of an industry.
struct SlIndustryProduced {
    load_description: LoadDescription,
}
static SL_INDUSTRY_PRODUCED: SlIndustryProduced = SlIndustryProduced {
    load_description: LoadDescription::new(),
};

/// `SlIndustryProduced::description`.
static SL_INDUSTRY_PRODUCED_DESC: [SaveLoad; 4] = [
    sle_var(
        b"cargo",
        offset_of!(ProducedCargo, cargo),
        VarTypes::SLE_UINT8,
    ),
    sle_var(
        b"waiting",
        offset_of!(ProducedCargo, waiting),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"rate",
        offset_of!(ProducedCargo, rate),
        VarTypes::SLE_UINT8,
    ),
    sleg_structlist(b"history", &SL_INDUSTRY_PRODUCED_HISTORY),
];

/// `_industry_produced_sl_compat`.
static INDUSTRY_PRODUCED_SL_COMPAT: [SaveLoadCompat; 3] =
    [slc_var(b"cargo"), slc_var(b"waiting"), slc_var(b"rate")];

/// `&i->produced` of the industry `object`.
#[expect(unsafe_code, reason = "the address of a live record's field")]
fn produced(object: *mut c_void) -> *mut NativeVec<ProducedCargo> {
    // SAFETY: The module's contract: a live industry; no reference is formed.
    unsafe { &raw mut (*object.cast::<Industry>()).produced }
}

impl StructHandler for SlIndustryProduced {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_vector(services, produced(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        load_vector(
            services,
            produced(object),
            INDUSTRY_NUM_OUTPUTS,
            || ProducedCargo::new(CargoType::from_base(0)),
            self.load_description.get(),
        )
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_INDUSTRY_PRODUCED_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &INDUSTRY_PRODUCED_SL_COMPAT
    }

    fn load_description(&self) -> &'static LoadDescription {
        &SL_INDUSTRY_PRODUCED.load_description
    }
}

/// The two rows of a staged array: its first `original` elements from `from`, then all `extended`
/// of them from `SLV_EXTEND_INDUSTRY_CARGO_SLOTS` to `SLV_INDUSTRY_CARGO_REORGANISE`.
fn old_arrays(
    name: &'static [u8],
    address: *mut c_void,
    conv: VarTypes,
    [original, extended]: [usize; 2],
    from: SaveLoadVersion,
) -> [SaveLoad; 2] {
    [
        sleg_condarr(
            name,
            address,
            conv,
            original as u16,
            from,
            SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
        ),
        sleg_condarr(
            name,
            address,
            conv,
            extended as u16,
            SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
            SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE,
        ),
    ]
}

const MIN: SaveLoadVersion = SaveLoadVersion::SL_MIN_VERSION;
const MAX: SaveLoadVersion = SaveLoadVersion::SL_MAX_VERSION;

/// The rows of `_industry_desc` from `counter` to `last_cargo_accepted_at`.
fn production_desc() -> [SaveLoad; 13] {
    [
        sle_var(
            b"counter",
            offset_of!(Industry, counter),
            VarTypes::SLE_UINT16,
        ),
        sle_var(b"type", offset_of!(Industry, r#type), VarTypes::SLE_UINT8),
        sle_var(b"owner", offset_of!(Industry, owner), VarTypes::SLE_UINT8),
        sle_var(
            b"random_colour",
            offset_of!(Industry, random_colour),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"last_prod_year",
            offset_of!(Industry, last_prod_year),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_I32),
            MIN,
            SaveLoadVersion::SLV_31,
        ),
        sle_condvar(
            b"last_prod_year",
            offset_of!(Industry, last_prod_year),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_31,
            MAX,
        ),
        sle_var(
            b"was_cargo_delivered",
            offset_of!(Industry, was_cargo_delivered),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"ctlflags",
            offset_of!(Industry, ctlflags),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GS_INDUSTRY_CONTROL,
            MAX,
        ),
        sle_condvar(
            b"founder",
            offset_of!(Industry, founder),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_70,
            MAX,
        ),
        sle_condvar(
            b"construction_date",
            offset_of!(Industry, construction_date),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_70,
            MAX,
        ),
        sle_condvar(
            b"construction_type",
            offset_of!(Industry, construction_type),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_70,
            MAX,
        ),
        sleg_condvar(
            b"last_cargo_accepted_at[0]",
            old!(last_accepted),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_70,
            SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
        ),
        sleg_condarr(
            b"last_cargo_accepted_at",
            old!(last_accepted),
            VarTypes::SLE_INT32,
            16,
            SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
            SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE,
        ),
    ]
}

/// The rows of `_industry_desc` from `selected_layout` to its end, with the text at `text`.
fn layout_desc(text: *mut Vec<u8>) -> [SaveLoad; 10] {
    [
        sle_condvar(
            b"selected_layout",
            offset_of!(Industry, selected_layout),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_73,
            MAX,
        ),
        sle_condvar(
            b"exclusive_supplier",
            offset_of!(Industry, exclusive_supplier),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GS_INDUSTRY_CONTROL,
            MAX,
        ),
        sle_condvar(
            b"exclusive_consumer",
            offset_of!(Industry, exclusive_consumer),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GS_INDUSTRY_CONTROL,
            MAX,
        ),
        sleg_condarr(
            b"storage",
            OLD_IND_PERSISTENT_STORAGE.get().cast(),
            VarTypes::SLE_UINT32,
            16,
            SaveLoadVersion::SLV_76,
            SaveLoadVersion::SLV_161,
        ),
        sle_condref(
            b"psa",
            offset_of!(Industry, psa),
            SLRefType::REF_STORAGE,
            SaveLoadVersion::SLV_161,
            MAX,
        ),
        sle_condvar(
            b"random",
            offset_of!(Industry, random),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_82,
            MAX,
        ),
        sleg_condsstr(
            b"text",
            text,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
            SaveLoadVersion::SLV_INDUSTRY_TEXT,
            MAX,
        ),
        sle_condvar(
            b"valid_history",
            offset_of!(Industry, valid_history),
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_INDUSTRY_NUM_VALID_HISTORY,
            MAX,
        ),
        sleg_condstructlist(
            b"accepted",
            &SL_INDUSTRY_ACCEPTED,
            SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE,
            MAX,
        ),
        sleg_condstructlist(
            b"produced",
            &SL_INDUSTRY_PRODUCED,
            SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE,
            MAX,
        ),
    ]
}

/// `_industry_desc`, with the text at the row's staging.
fn industry_desc([text]: [*mut Vec<u8>; 1]) -> Vec<SaveLoad> {
    const INPUTS: [usize; 2] = [INDUSTRY_ORIGINAL_NUM_INPUTS, INDUSTRY_NUM_INPUTS];
    const OUTPUTS: [usize; 2] = [INDUSTRY_ORIGINAL_NUM_OUTPUTS, INDUSTRY_NUM_OUTPUTS];
    let mut desc = vec![
        sle_condvar(
            b"location.tile",
            offset_of!(Industry, location.tile),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            MIN,
            SaveLoadVersion::SLV_6,
        ),
        sle_condvar(
            b"location.tile",
            offset_of!(Industry, location.tile),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            MAX,
        ),
        sle_var(
            b"location.w",
            offset_of!(Industry, location.w),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        ),
        sle_var(
            b"location.h",
            offset_of!(Industry, location.h),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        ),
        sle_ref(b"town", offset_of!(Industry, town), SLRefType::REF_TOWN),
        sle_condref(
            b"neutral_station",
            offset_of!(Industry, neutral_station),
            SLRefType::REF_STATION,
            SaveLoadVersion::SLV_SERVE_NEUTRAL_INDUSTRIES,
            MAX,
        ),
    ];
    desc.extend(old_arrays(
        b"produced_cargo",
        old!(produced_cargo),
        VarTypes::SLE_UINT8,
        OUTPUTS,
        SaveLoadVersion::SLV_78,
    ));
    desc.extend(old_arrays(
        b"incoming_cargo_waiting",
        old!(accepted_waiting),
        VarTypes::SLE_UINT16,
        INPUTS,
        SaveLoadVersion::SLV_70,
    ));
    desc.extend(old_arrays(
        b"produced_cargo_waiting",
        old!(produced_waiting),
        VarTypes::SLE_UINT16,
        OUTPUTS,
        MIN,
    ));
    desc.extend(old_arrays(
        b"production_rate",
        old!(rate),
        VarTypes::SLE_UINT8,
        OUTPUTS,
        MIN,
    ));
    desc.extend(old_arrays(
        b"accepts_cargo",
        old!(accepted_cargo),
        VarTypes::SLE_UINT8,
        INPUTS,
        SaveLoadVersion::SLV_78,
    ));
    desc.push(sle_var(
        b"prod_level",
        offset_of!(Industry, prod_level),
        VarTypes::SLE_UINT8,
    ));
    for (name, address) in [
        (&b"this_month_production"[..], old!(this_month_production)),
        (b"this_month_transported", old!(this_month_transported)),
        (b"last_month_production", old!(last_month_production)),
        (b"last_month_transported", old!(last_month_transported)),
    ] {
        desc.extend(old_arrays(
            name,
            address,
            VarTypes::SLE_UINT16,
            OUTPUTS,
            MIN,
        ));
    }
    desc.extend(production_desc());
    desc.extend(layout_desc(text));
    desc
}

/// `_industry_sl_compat`: original field order for `_industry_desc`.
static INDUSTRY_SL_COMPAT: [SaveLoadCompat; 40] = [
    slc_var(b"location.tile"),
    slc_var(b"location.w"),
    slc_var(b"location.h"),
    slc_var(b"town"),
    slc_var(b"neutral_station"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_61),
    slc_var(b"produced_cargo"),
    slc_var(b"incoming_cargo_waiting"),
    slc_var(b"produced_cargo_waiting"),
    slc_var(b"production_rate"),
    slc_null(3, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_61),
    slc_var(b"accepts_cargo"),
    slc_var(b"prod_level"),
    slc_var(b"this_month_production"),
    slc_var(b"this_month_transported"),
    slc_null(
        2,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
    ),
    slc_null(
        16,
        SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS,
        SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE,
    ),
    slc_var(b"last_month_production"),
    slc_var(b"last_month_transported"),
    slc_var(b"counter"),
    slc_var(b"type"),
    slc_var(b"owner"),
    slc_var(b"random_colour"),
    slc_var(b"last_prod_year"),
    slc_var(b"was_cargo_delivered"),
    slc_var(b"ctlflags"),
    slc_var(b"founder"),
    slc_var(b"construction_date"),
    slc_var(b"construction_type"),
    slc_var(b"last_cargo_accepted_at[0]"),
    slc_var(b"last_cargo_accepted_at"),
    slc_var(b"selected_layout"),
    slc_var(b"exclusive_supplier"),
    slc_var(b"exclusive_consumer"),
    slc_var(b"storage"),
    slc_var(b"psa"),
    slc_null(1, SaveLoadVersion::SLV_82, SaveLoadVersion::SLV_197),
    slc_var(b"random"),
    slc_var(b"text"),
    slc_null(32, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// The text of an `Industry`.
fn industry_text() -> StagedTexts<Industry, 1> {
    #[expect(unsafe_code, reason = "the address of a live record's field")]
    fn text(i: *mut Industry) -> *mut NativeVec<u8> {
        // SAFETY: A live industry; no reference is formed.
        unsafe { &raw mut (*i).text }
    }
    StagedTexts::new([text])
}

/// `INDYChunkHandler::LoadMoveAcceptsProduced`: move the staged arrays' first `inputs` and
/// `outputs` elements to the slots of `i`.
#[expect(
    unsafe_code,
    reason = "reads the staged arrays into the loaded industry"
)]
fn load_move_accepts_produced(i: *mut Industry, inputs: usize, outputs: usize) {
    // SAFETY: The module's contract: the codec's serialized thread and the industry being
    // loaded; nothing below reaches either.
    let (i, old) = unsafe { (&mut *i, &*OLD.get()) };
    i.accepted.reserve(inputs);
    for j in 0..inputs {
        let mut a = AcceptedCargo::new(old.accepted_cargo[j]);
        a.waiting = old.accepted_waiting[j];
        a.last_accepted = old.last_accepted[j];
        i.accepted.push(a);
    }

    i.produced.reserve(outputs);
    for j in 0..outputs {
        let mut p = ProducedCargo::new(old.produced_cargo[j]);
        p.waiting = old.produced_waiting[j];
        p.rate = old.rate[j];
        p.history[usize::from(THIS_MONTH)] = ProducedHistory {
            production: old.this_month_production[j],
            transported: old.this_month_transported[j],
        };
        p.history[usize::from(LAST_MONTH)] = ProducedHistory {
            production: old.last_month_production[j],
            transported: old.last_month_transported[j],
        };
        i.produced.push(p);
    }
}

/// The `valid_history` of an industry whose savegame lacks it, from its loaded slots.
fn assumed_valid_history(produced: &[ProducedCargo]) -> ValidHistoryMask {
    /* The last month has always been recorded. */
    let last_month = usize::from(LAST_MONTH);
    let mut oldest_valid = last_month;
    if !version_before(SaveLoadVersion::SLV_PRODUCTION_HISTORY) {
        /* History was extended but we did not keep track of valid history, so assume it from the oldest non-zero value. */
        for p in produced {
            if !is_valid_cargo_type(p.cargo) {
                continue;
            }
            for (n, h) in p.history.iter().enumerate().skip(last_month) {
                if h.production == 0 && h.transported == 0 {
                    continue;
                }
                oldest_valid = oldest_valid.max(n);
            }
        }
    }
    /* Set mask bits up to and including the oldest valid record. */
    (u64::MAX >> (u64::BITS as usize - (oldest_valid + 1 - last_month))) << last_month
}

/// `INDYChunkHandler`.
pub(super) struct IndyChunkHandler;

/// The chunk of the industries.
pub(super) static INDY: IndyChunkHandler = IndyChunkHandler;

impl RustChunkHandler for IndyChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"INDY")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let text = industry_text();
        let description = industry_desc(text.addresses());
        sl_table_header(services, &description)?;

        /* Write the industries */
        for ind in INDUSTRY_POOL.iter() {
            set_array_index(u32::from(industry_index(ind).base()));
            text.save(services, ind, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "IndustryID(index) converts the int to uint16_t"
    )]
    #[expect(unsafe_code, reason = "fills the loaded industries in place")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let text = industry_text();
        let description = industry_desc(text.addresses());
        let slt = sl_compat_table_header(services, &description, &INDUSTRY_SL_COMPAT)?;

        // SAFETY: The module's contract: the codec's serialized thread; the borrow ends here.
        unsafe { (*OLD.get()).reset() };

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let i = INDUSTRY_POOL
                .allocate_at(IndustryID::from_base(index as u16), |index| {
                    Industry::new(index, TileIndex::INVALID_TILE)
                })
                .map_err(corrupt)?;
            text.load(services, i, &slt)?;

            /* Before savegame version 161, persistent storages were not stored in a pool. */
            if version_before(SaveLoadVersion::SLV_161) && !version_before(SaveLoadVersion::SLV_76)
            {
                /* Store the old persistent storage. The GRFID will be added later. */
                let storage = shared_services(services).sprite_groups().storage();
                native_assert!(PersistentStorageRef::can_allocate_item(storage));
                let psa = PersistentStorageRef::new(
                    storage,
                    0,
                    GrfSpecFeature::GSF_INVALID,
                    TileIndex::from_base(0),
                );
                // SAFETY: The module's contract: the industry being loaded, and one copy
                // of the staged array.
                unsafe {
                    (*i).psa = psa.shell();
                    psa.set_first_values(*OLD_IND_PERSISTENT_STORAGE.get());
                }
            }
            if version_before(SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS) {
                load_move_accepts_produced(
                    i,
                    INDUSTRY_ORIGINAL_NUM_INPUTS,
                    INDUSTRY_ORIGINAL_NUM_OUTPUTS,
                );
            } else if version_before(SaveLoadVersion::SLV_INDUSTRY_CARGO_REORGANISE) {
                load_move_accepts_produced(i, INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS);
            }

            if version_before(SaveLoadVersion::SLV_INDUSTRY_NUM_VALID_HISTORY) {
                // SAFETY: The module's contract: the industry being loaded; the borrow of its
                // slots ends before the store.
                unsafe { (*i).valid_history = assumed_valid_history(&(*i).produced) };
            }

            industry_registry_insert(industry_type(i), industry_index(i));
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let text = industry_text();
        let description = industry_desc(text.addresses());
        for i in INDUSTRY_POOL.iter() {
            sl_object(services, i.cast(), &description)?;
        }
        Ok(())
    }
}

/// Description of the data to save and load in `IndustryBuildData`.
fn industry_builder_desc() -> [SaveLoad; 1] {
    [sleg_var(
        b"wanted_inds",
        wanted_inds().cast(),
        VarTypes::SLE_UINT32,
    )]
}

/// Original field order for `_industry_builder_desc`.
static INDUSTRY_BUILDER_SL_COMPAT: [SaveLoadCompat; 1] = [slc_var(b"wanted_inds")];

/// Industry builder.
pub(super) struct IBLDChunkHandler;

/// The chunk of the industry builder.
pub(super) static IBLD: IBLDChunkHandler = IBLDChunkHandler;

impl RustChunkHandler for IBLDChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"IBLD")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let description = industry_builder_desc();
        sl_table_header(services, &description)?;

        set_array_index(0);
        sl_object(services, std::ptr::null_mut(), &description)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(
            services,
            &industry_builder_desc(),
            &INDUSTRY_BUILDER_SL_COMPAT,
        )?;

        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
            return Ok(());
        }
        sl_object(services, std::ptr::null_mut(), &slt)?;
        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
            return Err(corrupt("Too many IBLD entries"));
        }
        Ok(())
    }
}

/// Description of the data to save and load in `IndustryTypeBuildData`.
static INDUSTRYTYPE_BUILDER_DESC: [SaveLoad; 5] = [
    sle_var(
        b"probability",
        offset_of!(BuildFields, probability),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"min_number",
        offset_of!(BuildFields, min_number),
        VarTypes::SLE_UINT8,
    ),
    sle_var(
        b"target_count",
        offset_of!(BuildFields, target_count),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"max_wait",
        offset_of!(BuildFields, max_wait),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"wait_count",
        offset_of!(BuildFields, wait_count),
        VarTypes::SLE_UINT16,
    ),
];

/// Original field order for `_industrytype_builder_desc`.
static INDUSTRYTYPE_BUILDER_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"probability"),
    slc_var(b"min_number"),
    slc_var(b"target_count"),
    slc_var(b"max_wait"),
    slc_var(b"wait_count"),
];

/// Industry-type build data.
pub(super) struct ITBLChunkHandler;

/// The chunk of the industry-type build data.
pub(super) static ITBL: ITBLChunkHandler = ITBLChunkHandler;

impl RustChunkHandler for ITBLChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ITBL")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &INDUSTRYTYPE_BUILDER_DESC)?;

        for i in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
            set_array_index(u32::from(i));
            sl_object(
                services,
                industry_type_build_data(IndustryType::from_base(i)).cast(),
                &INDUSTRYTYPE_BUILDER_DESC,
            )?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(
            services,
            &INDUSTRYTYPE_BUILDER_DESC,
            &INDUSTRYTYPE_BUILDER_SL_COMPAT,
        )?;

        reset_industry_type_build_data();
        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            // Any other negative index is out of range as the original's `uint`.
            let Some(it) = u8::try_from(index)
                .ok()
                .filter(|&it| it < IndustryType::NUM_INDUSTRYTYPES.base())
            else {
                return Err(corrupt("Too many industry builder datas"));
            };
            sl_object(
                services,
                industry_type_build_data(IndustryType::from_base(it)).cast(),
                &slt,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
