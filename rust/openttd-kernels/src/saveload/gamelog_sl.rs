/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `gamelog_sl.cpp` and `compat/gamelog_sl_compat.h`: code handling saving and loading of gamelog
//! data.
//!
//! The rows are the records of `gamelog_internal.rs`, which the tables address in place: an
//! action at a [`LoggedAction`], a change at a [`LoggedChange`], and the members of a change at
//! the record inside it. No borrow of the log spans a codec call, and the crash handler saves
//! the log through the same entries, so the save path takes no lock and builds no table.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_var, sle_arr, sle_condarr,
    sle_condsstr, sle_condvar, sle_savebyte, sle_sstr, sle_var, sleg_struct, sleg_structlist,
    through,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::struct_vector::Container;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, read_byte, set_array_index, set_struct_list_length,
    version_before,
};
use crate::game_state::GameState;
use crate::gamelog;
use crate::gamelog_internal::{
    GamelogActionType, GamelogChangeType, GamelogInternalData, LoggedAction, LoggedChange,
    LoggedChangeGRFBug, LoggedChangeGRFMoved, LoggedChangeGRFParameterChanged,
    LoggedChangeGRFRemoved, LoggedChangeMode, LoggedChangeOldVersion, LoggedChangeRevision,
    LoggedChangeSettingChanged,
};
use crate::md5::MD5_HASH_BYTES;
use crate::newgrf_config::GRFIdentifier;
use crate::services_assert::native_assert;
use crate::string_validation::str_make_valid;
use std::ffi::c_void;
use std::mem::offset_of;

/// The handler of one type of change, whose members the action's table holds for every change:
/// it passes over a change of another type.
struct SlGamelogChange {
    /// The record inside a change of the handler's type.
    record: fn(&mut LoggedChange) -> Option<*mut c_void>,
    description: &'static [SaveLoad],
    compat_description: &'static [SaveLoadCompat],
    load_description: LoadDescription,
}

/// A handler's `record` for the variant `$variant`.
macro_rules! record {
    ($variant:ident) => {
        |lc| match lc {
            LoggedChange::$variant(record) => Some((&raw mut *record).cast()),
            _ => None,
        }
    };
}

impl SlGamelogChange {
    const fn new(
        record: fn(&mut LoggedChange) -> Option<*mut c_void>,
        description: &'static [SaveLoad],
        compat_description: &'static [SaveLoadCompat],
    ) -> Self {
        Self {
            record,
            description,
            compat_description,
            load_description: LoadDescription::new(),
        }
    }

    /// The record inside `lc`, a live change, if it is of the handler's type.
    #[expect(
        unsafe_code,
        reason = "a borrow of the change the action's table names"
    )]
    fn record(&self, lc: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: The table's object is a live change; the borrow ends before a codec call.
        (self.record)(unsafe { &mut *lc.cast::<LoggedChange>() })
    }
}

impl StructHandler for SlGamelogChange {
    fn save(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        let Some(record) = self.record(lc) else {
            return Ok(());
        };
        sl_object(services, record, self.description)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        let Some(record) = self.record(lc) else {
            return Ok(());
        };
        sl_object(services, record, self.load_description.get())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.load(services, lc)
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.description
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        self.compat_description
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// `SlGamelogMode`.
static MODE: SlGamelogChange = SlGamelogChange::new(
    record!(Mode),
    const {
        &[
            sle_var(
                b"mode.mode",
                offset_of!(LoggedChangeMode, mode),
                VarTypes::SLE_UINT8,
            ),
            sle_var(
                b"mode.landscape",
                offset_of!(LoggedChangeMode, landscape),
                VarTypes::SLE_UINT8,
            ),
        ]
    },
    &[slc_var(b"mode.mode"), slc_var(b"mode.landscape")],
);

/// `SlGamelogRevision::GAMELOG_REVISION_LENGTH`.
const GAMELOG_REVISION_LENGTH: usize = 15;

/// `SlGamelogRevision::revision_text`: the text of a savegame that holds it as an array.
static REVISION_TEXT: GameState<[u8; GAMELOG_REVISION_LENGTH]> =
    GameState::new([0; GAMELOG_REVISION_LENGTH]);

/// The address of [`REVISION_TEXT`], whatever the object.
extern "C" fn revision_text_address(_: *mut c_void, _: usize) -> *mut c_void {
    REVISION_TEXT.get().cast()
}

/// `SlGamelogRevision`.
struct SlGamelogRevision(SlGamelogChange);

static REVISION: SlGamelogRevision = SlGamelogRevision(SlGamelogChange::new(
    record!(Revision),
    const {
        &[
            through(
                revision_text_address,
                sle_condarr(
                    b"revision.text",
                    0,
                    VarTypes::SLE_UINT8,
                    GAMELOG_REVISION_LENGTH as u16,
                    SaveLoadVersion::SL_MIN_VERSION,
                    SaveLoadVersion::SLV_STRING_GAMELOG,
                ),
            ),
            sle_condsstr(
                b"revision.text",
                offset_of!(LoggedChangeRevision, text),
                VarTypes::SLE_STR,
                SaveLoadVersion::SLV_STRING_GAMELOG,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_var(
                b"revision.newgrf",
                offset_of!(LoggedChangeRevision, newgrf),
                VarTypes::SLE_UINT32,
            ),
            sle_var(
                b"revision.slver",
                offset_of!(LoggedChangeRevision, slver),
                VarTypes::SLE_UINT16,
            ),
            sle_var(
                b"revision.modified",
                offset_of!(LoggedChangeRevision, modified),
                VarTypes::SLE_UINT8,
            ),
        ]
    },
    &[
        slc_var(b"revision.text"),
        slc_var(b"revision.newgrf"),
        slc_var(b"revision.slver"),
        slc_var(b"revision.modified"),
    ],
));

impl StructHandler for SlGamelogRevision {
    fn save(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.0.save(services, lc)
    }

    #[expect(
        unsafe_code,
        reason = "the loaded change and the serialized array beside it"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.0.load(services, lc)?;

        // SAFETY: The table's object is a live change, and the codec's thread is the only one
        // that reaches the array; both borrows end here.
        let (lc, revision_text) =
            unsafe { (&mut *lc.cast::<LoggedChange>(), &*REVISION_TEXT.get()) };
        if let LoggedChange::Revision(lc) = lc
            && version_before(SaveLoadVersion::SLV_STRING_GAMELOG)
        {
            lc.text = str_make_valid(revision_text);
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.load(services, lc)
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.0.description()
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        self.0.compat_description()
    }

    fn load_description(&self) -> &LoadDescription {
        self.0.load_description()
    }
}

/// `SlGamelogOldver`.
static OLDVER: SlGamelogChange = SlGamelogChange::new(
    record!(OldVersion),
    const {
        &[
            sle_var(
                b"oldver.type",
                offset_of!(LoggedChangeOldVersion, r#type),
                VarTypes::SLE_UINT32,
            ),
            sle_var(
                b"oldver.version",
                offset_of!(LoggedChangeOldVersion, version),
                VarTypes::SLE_UINT32,
            ),
        ]
    },
    &[slc_var(b"oldver.type"), slc_var(b"oldver.version")],
);

/// `SlGamelogSetting`.
static SETTING: SlGamelogChange = SlGamelogChange::new(
    record!(SettingChanged),
    const {
        &[
            sle_sstr(
                b"setting.name",
                offset_of!(LoggedChangeSettingChanged, name),
                VarTypes::SLE_STR,
            ),
            sle_var(
                b"setting.oldval",
                offset_of!(LoggedChangeSettingChanged, oldval),
                VarTypes::SLE_INT32,
            ),
            sle_var(
                b"setting.newval",
                offset_of!(LoggedChangeSettingChanged, newval),
                VarTypes::SLE_INT32,
            ),
        ]
    },
    &[
        slc_var(b"setting.name"),
        slc_var(b"setting.oldval"),
        slc_var(b"setting.newval"),
    ],
);

/// `SlGamelogGrfadd`.
static GRFADD: SlGamelogChange = SlGamelogChange::new(
    record!(GRFAdd),
    const {
        &[
            sle_var(
                b"grfadd.grfid",
                offset_of!(GRFIdentifier, grfid),
                VarTypes::SLE_UINT32,
            ),
            sle_arr(
                b"grfadd.md5sum",
                offset_of!(GRFIdentifier, md5sum),
                VarTypes::SLE_UINT8,
                MD5_HASH_BYTES as u16,
            ),
        ]
    },
    &[slc_var(b"grfadd.grfid"), slc_var(b"grfadd.md5sum")],
);

/// `SlGamelogGrfrem`.
static GRFREM: SlGamelogChange = SlGamelogChange::new(
    record!(GRFRemoved),
    const {
        &[sle_var(
            b"grfrem.grfid",
            offset_of!(LoggedChangeGRFRemoved, grfid),
            VarTypes::SLE_UINT32,
        )]
    },
    &[slc_var(b"grfrem.grfid")],
);

/// `SlGamelogGrfcompat`.
static GRFCOMPAT: SlGamelogChange = SlGamelogChange::new(
    record!(GRFChanged),
    const {
        &[
            sle_var(
                b"grfcompat.grfid",
                offset_of!(GRFIdentifier, grfid),
                VarTypes::SLE_UINT32,
            ),
            sle_arr(
                b"grfcompat.md5sum",
                offset_of!(GRFIdentifier, md5sum),
                VarTypes::SLE_UINT8,
                MD5_HASH_BYTES as u16,
            ),
        ]
    },
    &[slc_var(b"grfcompat.grfid"), slc_var(b"grfcompat.md5sum")],
);

/// `SlGamelogGrfparam`.
static GRFPARAM: SlGamelogChange = SlGamelogChange::new(
    record!(GRFParameterChanged),
    const {
        &[sle_var(
            b"grfparam.grfid",
            offset_of!(LoggedChangeGRFParameterChanged, grfid),
            VarTypes::SLE_UINT32,
        )]
    },
    &[slc_var(b"grfparam.grfid")],
);

/// `SlGamelogGrfmove`.
static GRFMOVE: SlGamelogChange = SlGamelogChange::new(
    record!(GRFMoved),
    const {
        &[
            sle_var(
                b"grfmove.grfid",
                offset_of!(LoggedChangeGRFMoved, grfid),
                VarTypes::SLE_UINT32,
            ),
            sle_var(
                b"grfmove.offset",
                offset_of!(LoggedChangeGRFMoved, offset),
                VarTypes::SLE_INT32,
            ),
        ]
    },
    &[slc_var(b"grfmove.grfid"), slc_var(b"grfmove.offset")],
);

/// `SlGamelogGrfbug`.
static GRFBUG: SlGamelogChange = SlGamelogChange::new(
    record!(GRFBug),
    const {
        &[
            sle_var(
                b"grfbug.data",
                offset_of!(LoggedChangeGRFBug, data),
                VarTypes::SLE_UINT64,
            ),
            sle_var(
                b"grfbug.grfid",
                offset_of!(LoggedChangeGRFBug, grfid),
                VarTypes::SLE_UINT32,
            ),
            sle_var(
                b"grfbug.bug",
                offset_of!(LoggedChangeGRFBug, bug),
                VarTypes::SLE_UINT8,
            ),
        ]
    },
    &[
        slc_var(b"grfbug.data"),
        slc_var(b"grfbug.grfid"),
        slc_var(b"grfbug.bug"),
    ],
);

/// `_is_emergency_save`.
static IS_EMERGENCY_SAVE: GameState<bool> = GameState::new(true);

/// The address of [`IS_EMERGENCY_SAVE`], whatever the object.
extern "C" fn is_emergency_save_address(_: *mut c_void, _: usize) -> *mut c_void {
    IS_EMERGENCY_SAVE.get().cast()
}

/// `SlGamelogEmergency`.
struct SlGamelogEmergency(SlGamelogChange);

/* We need to store something, so store a "true" value. */
static EMERGENCY: SlGamelogEmergency = SlGamelogEmergency(SlGamelogChange::new(
    |lc| matches!(lc, LoggedChange::EmergencySave).then_some((&raw mut *lc).cast()),
    const {
        &[through(
            is_emergency_save_address,
            sle_condvar(
                b"is_emergency_save",
                0,
                VarTypes::SLE_BOOL,
                SaveLoadVersion::SLV_RIFF_TO_ARRAY,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
        )]
    },
    &[slc_var(b"is_emergency_save")],
));

impl StructHandler for SlGamelogEmergency {
    #[expect(unsafe_code, reason = "a store of the serialized static")]
    fn save(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        if self.0.record(lc).is_none() {
            return Ok(());
        }

        // SAFETY: The codec's thread is the only one that reaches the static.
        unsafe { *IS_EMERGENCY_SAVE.get() = true };
        self.0.save(services, lc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.0.load(services, lc)
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, lc: *mut c_void) -> Status {
        self.load(services, lc)
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.0.description()
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        self.0.compat_description()
    }

    fn load_description(&self) -> &LoadDescription {
        self.0.load_description()
    }
}

/// `SlGamelogAction::description`, of a [`LoggedChange`]. The type byte is the change's
/// discriminant, its first byte.
static ACTION_DESC: [SaveLoad; 12] = [
    sle_savebyte(b"ct", 0),
    sleg_struct(b"mode", &MODE),
    sleg_struct(b"revision", &REVISION),
    sleg_struct(b"oldver", &OLDVER),
    sleg_struct(b"setting", &SETTING),
    sleg_struct(b"grfadd", &GRFADD),
    sleg_struct(b"grfrem", &GRFREM),
    sleg_struct(b"grfcompat", &GRFCOMPAT),
    sleg_struct(b"grfparam", &GRFPARAM),
    sleg_struct(b"grfmove", &GRFMOVE),
    sleg_struct(b"grfbug", &GRFBUG),
    sleg_struct(b"emergency", &EMERGENCY),
];

/// Original field order for `SlGamelogAction`.
static ACTION_SL_COMPAT: [SaveLoadCompat; 12] = [
    slc_var(b"ct"),
    slc_var(b"mode"),
    slc_var(b"revision"),
    slc_var(b"oldver"),
    slc_var(b"setting"),
    slc_var(b"grfadd"),
    slc_var(b"grfrem"),
    slc_var(b"grfcompat"),
    slc_var(b"grfparam"),
    slc_var(b"grfmove"),
    slc_var(b"grfbug"),
    slc_var(b"emergency"),
];

/// `SlGamelogAction`: the changes of a [`LoggedAction`].
struct SlGamelogAction {
    load_description: LoadDescription,
}

static ACTION: SlGamelogAction = SlGamelogAction {
    load_description: LoadDescription::new(),
};

impl SlGamelogAction {
    /// `LoadChange`: load a change of type `ct` and append it to the live action `la`.
    #[expect(unsafe_code, reason = "appends to the loaded action")]
    fn load_change(
        &self,
        services: &OpenTTDSaveLoadServices,
        la: *mut LoggedAction,
        ct: u8,
    ) -> Status {
        let Some(mut lc) = LoggedChange::make(GamelogChangeType::from_underlying(ct)) else {
            return Err(corrupt("Invalid gamelog action type"));
        };
        sl_object(services, (&raw mut lc).cast(), self.load_description.get())?;
        // SAFETY: The table's object is a live action; the borrow ends with the statement.
        unsafe { &mut (*la).change }.push(lc);
        Ok(())
    }
}

impl StructHandler for SlGamelogAction {
    /// The original asserts that each type is below `GLCT_END`, which every change's is.
    #[expect(unsafe_code, reason = "walks the saved action's changes in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, la: *mut c_void) -> Status {
        // SAFETY: The table's object is a live action, which nothing changes while it is saved;
        // the borrow ends here.
        let (changes, length) = unsafe {
            let change = &mut (*la.cast::<LoggedAction>()).change;
            (change.as_mut_ptr(), change.len())
        };
        set_struct_list_length(services, length);

        for i in 0..length {
            sl_object(services, changes.wrapping_add(i).cast(), &ACTION_DESC)?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "reserves in the loaded action")]
    fn load(&self, services: &OpenTTDSaveLoadServices, la: *mut c_void) -> Status {
        let la = la.cast::<LoggedAction>();
        if version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) {
            loop {
                let r#type = read_byte(services)?;
                if GamelogChangeType::from_underlying(r#type) == GamelogChangeType::GLCT_NONE {
                    return Ok(());
                }
                if GamelogChangeType::from_underlying(r#type) >= GamelogChangeType::GLCT_END {
                    return Err(corrupt("Invalid gamelog change type"));
                }
                self.load_change(services, la, r#type)?;
            }
        }

        let length = get_struct_list_length(services, u32::MAX as usize)?;
        // SAFETY: The table's object is a live action; the borrow ends with the statement.
        Container::reserve(unsafe { &mut (*la).change }, length);

        for _ in 0..length {
            let r#type = read_byte(services)?;
            self.load_change(services, la, r#type)?;
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, la: *mut c_void) -> Status {
        self.load(services, la)
    }

    fn description(&self) -> &'static [SaveLoad] {
        &ACTION_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &ACTION_SL_COMPAT
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// `_gamelog_desc`.
static GAMELOG_DESC: [SaveLoad; 4] = [
    sle_condvar(
        b"at",
        offset_of!(LoggedAction, at),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_RIFF_TO_ARRAY,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"tick",
        offset_of!(LoggedAction, tick),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U64),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_U64_TICK_COUNTER,
    ),
    sle_condvar(
        b"tick",
        offset_of!(LoggedAction, tick),
        VarTypes::SLE_UINT64,
        SaveLoadVersion::SLV_U64_TICK_COUNTER,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_structlist(b"action", &ACTION),
];

/// Original field order for `_gamelog_desc`.
static GAMELOG_SL_COMPAT: [SaveLoadCompat; 3] =
    [slc_var(b"at"), slc_var(b"tick"), slc_var(b"action")];

/// `GLOGChunkHandler`.
pub(super) struct GLOGChunkHandler;

/// The chunk of the gamelog.
pub(super) static GLOG: GLOGChunkHandler = GLOGChunkHandler;

/// `gamelog.data->action.emplace_back()`, with the type `at`: the new action of the live log
/// `data`, live until the log next grows.
#[expect(unsafe_code, reason = "appends to the live log")]
fn emplace_action(data: *mut GamelogInternalData, at: GamelogActionType) -> *mut LoggedAction {
    // SAFETY: The caller's live log, which nothing else reaches while it loads; the borrow ends
    // with the call.
    let action = unsafe { &mut (*data).action };
    action.push(LoggedAction {
        change: Vec::new(),
        at,
        tick: 0,
    });
    action.as_mut_ptr().wrapping_add(action.len() - 1)
}

impl GLOGChunkHandler {
    /// `LoadCommon`: load the chunk into the empty log `data`.
    #[expect(unsafe_code, reason = "a read of the live log")]
    fn load_common(services: &OpenTTDSaveLoadServices, data: *mut GamelogInternalData) -> Status {
        // SAFETY: The caller's live log; the borrow ends with the statement.
        native_assert!(unsafe { &(*data).action }.is_empty());

        let slt = sl_compat_table_header(services, &GAMELOG_DESC, &GAMELOG_SL_COMPAT)?;

        if version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) {
            loop {
                let r#type = GamelogActionType::from_underlying(read_byte(services)?);
                if r#type == GamelogActionType::GLAT_NONE {
                    return Ok(());
                }
                if r#type >= GamelogActionType::GLAT_END {
                    return Err(corrupt("Invalid gamelog action type"));
                }

                sl_object(services, emplace_action(data, r#type).cast(), &slt)?;
            }
        }

        while iterate_array(services)? != -1 {
            // `GamelogActionType at{}`.
            let la = emplace_action(data, GamelogActionType::GLAT_START);
            sl_object(services, la.cast(), &slt)?;
        }
        Ok(())
    }
}

impl RustChunkHandler for GLOGChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"GLOG")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "walks the live log in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &GAMELOG_DESC)?;

        // SAFETY: The live log, which nothing changes while it is saved; the borrow ends here.
        let (actions, length) = unsafe {
            let action = &mut (*gamelog::data()).action;
            (action.as_mut_ptr(), action.len())
        };
        for i in 0..length {
            set_array_index(i as u32);
            sl_object(services, actions.wrapping_add(i).cast(), &GAMELOG_DESC)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        Self::load_common(services, gamelog::data())
    }

    /// The preview loads the log to check it, and shows nothing of it.
    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        let mut data = GamelogInternalData { action: Vec::new() };
        Self::load_common(services, &raw mut data)
    }
}

#[cfg(test)]
mod tests;
