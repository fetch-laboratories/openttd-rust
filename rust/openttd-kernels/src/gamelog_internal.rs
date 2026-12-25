/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `gamelog_internal.h`, with the two enumerations of `gamelog.h`: the records of the gamelog,
//! which `gamelog.rs` makes and prints and `saveload/gamelog_sl.rs` saves and loads.
//!
//! No C++ sees a [`LoggedChange`], and a type that a savegame holds is tested before a change of
//! that type is made ([`LoggedChange::make`]). Texts are bytes: a savegame's need not be UTF-8.

use crate::landscape_type::LandscapeType;
use crate::newgrf_config::{GRFBug, GRFIdentifier};

/// `GamelogActionType`: the actions we log.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GamelogActionType(u8);
crate::enum_type::impl_underlying!(GamelogActionType, u8; to_underlying, from_underlying);
impl GamelogActionType {
    /// Game created
    pub const GLAT_START: Self = Self(0);
    /// Game loaded
    pub const GLAT_LOAD: Self = Self(1);
    /// GRF changed
    pub const GLAT_GRF: Self = Self(2);
    /// Cheat was used
    pub const GLAT_CHEAT: Self = Self(3);
    /// Setting changed
    pub const GLAT_SETTING: Self = Self(4);
    /// GRF bug was triggered
    pub const GLAT_GRFBUG: Self = Self(5);
    /// Emergency savegame
    pub const GLAT_EMERGENCY: Self = Self(6);
    /// So we know how many GLATs are there
    pub const GLAT_END: Self = Self(7);
    /// No logging active; in savegames, end of list
    pub const GLAT_NONE: Self = Self(0xFF);
}

/// `GamelogChangeType`: type of logged change.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct GamelogChangeType(u8);
crate::enum_type::impl_underlying!(GamelogChangeType, u8; from_underlying);
impl GamelogChangeType {
    /// Scenario editor x Game, different landscape
    pub(crate) const GLCT_MODE: Self = Self(0);
    /// Changed game revision string
    pub(crate) const GLCT_REVISION: Self = Self(1);
    /// Loaded from savegame without logged data
    pub(crate) const GLCT_OLDVER: Self = Self(2);
    /// Non-networksafe setting value changed
    pub(crate) const GLCT_SETTING: Self = Self(3);
    /// Added GRF
    pub(crate) const GLCT_GRFADD: Self = Self(4);
    /// Removed GRF
    pub(crate) const GLCT_GRFREM: Self = Self(5);
    /// Loading compatible GRF
    pub(crate) const GLCT_GRFCOMPAT: Self = Self(6);
    /// GRF parameter changed
    pub(crate) const GLCT_GRFPARAM: Self = Self(7);
    /// GRF order changed
    pub(crate) const GLCT_GRFMOVE: Self = Self(8);
    /// GRF bug triggered
    pub(crate) const GLCT_GRFBUG: Self = Self(9);
    /// Emergency savegame
    pub(crate) const GLCT_EMERGENCY: Self = Self(10);
    /// So we know how many GLCTs are there
    pub(crate) const GLCT_END: Self = Self(11);
    /// In savegames, end of list
    pub(crate) const GLCT_NONE: Self = Self(0xFF);
}

/// `LoggedChangeMode`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeMode {
    /// new game mode - Editor x Game
    pub(crate) mode: u8,
    /// landscape (temperate, arctic, ...)
    pub(crate) landscape: LandscapeType,
}

/// `LoggedChangeRevision`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeRevision {
    /// revision string, `_openttd_revision`
    pub(crate) text: Vec<u8>,
    /// `_openttd_newgrf_version`
    pub(crate) newgrf: u32,
    /// `_sl_version`
    pub(crate) slver: u16,
    /// `_openttd_revision_modified`
    pub(crate) modified: u8,
}

/// `LoggedChangeOldVersion`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeOldVersion {
    /// type of savegame, @see `SavegameType`
    pub(crate) r#type: u32,
    /// major and minor version OR ttdp version
    pub(crate) version: u32,
}

/// `LoggedChangeGRFRemoved`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeGRFRemoved {
    /// ID of removed GRF
    pub(crate) grfid: u32,
}

/// `LoggedChangeGRFParameterChanged`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeGRFParameterChanged {
    /// ID of GRF with changed parameters
    pub(crate) grfid: u32,
}

/// `LoggedChangeGRFMoved`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeGRFMoved {
    /// ID of moved GRF
    pub(crate) grfid: u32,
    /// offset, positive = move down
    pub(crate) offset: i32,
}

/// `LoggedChangeSettingChanged`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeSettingChanged {
    /// name of the setting
    pub(crate) name: Vec<u8>,
    /// old value
    pub(crate) oldval: i32,
    /// new value
    pub(crate) newval: i32,
}

/// `LoggedChangeGRFBug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedChangeGRFBug {
    /// additional data
    pub(crate) data: u64,
    /// ID of problematic GRF
    pub(crate) grfid: u32,
    /// type of bug, @see enum `GRFBugs`
    pub(crate) bug: GRFBug,
}

/// `LoggedChange`: one change, a record of its type. The discriminant is `ct`, the
/// `GamelogChangeType`, and as the first byte of the change it is what the savegame's type byte
/// is written from.
#[repr(u8)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LoggedChange {
    /// `LoggedChangeMode`.
    Mode(LoggedChangeMode) = GamelogChangeType::GLCT_MODE.0,
    /// `LoggedChangeRevision`.
    Revision(LoggedChangeRevision) = GamelogChangeType::GLCT_REVISION.0,
    /// `LoggedChangeOldVersion`.
    OldVersion(LoggedChangeOldVersion) = GamelogChangeType::GLCT_OLDVER.0,
    /// `LoggedChangeSettingChanged`.
    SettingChanged(LoggedChangeSettingChanged) = GamelogChangeType::GLCT_SETTING.0,
    /// `LoggedChangeGRFAdd`, a `GRFIdentifier`.
    GRFAdd(GRFIdentifier) = GamelogChangeType::GLCT_GRFADD.0,
    /// `LoggedChangeGRFRemoved`.
    GRFRemoved(LoggedChangeGRFRemoved) = GamelogChangeType::GLCT_GRFREM.0,
    /// `LoggedChangeGRFChanged`, a `GRFIdentifier`.
    GRFChanged(GRFIdentifier) = GamelogChangeType::GLCT_GRFCOMPAT.0,
    /// `LoggedChangeGRFParameterChanged`.
    GRFParameterChanged(LoggedChangeGRFParameterChanged) = GamelogChangeType::GLCT_GRFPARAM.0,
    /// `LoggedChangeGRFMoved`.
    GRFMoved(LoggedChangeGRFMoved) = GamelogChangeType::GLCT_GRFMOVE.0,
    /// `LoggedChangeGRFBug`.
    GRFBug(LoggedChangeGRFBug) = GamelogChangeType::GLCT_GRFBUG.0,
    /// `LoggedChangeEmergencySave`.
    EmergencySave = GamelogChangeType::GLCT_EMERGENCY.0,
}

impl LoggedChange {
    /// `MakeLoggedChange`: a change of type `ct` with every member at its default, or `None`
    /// when no change has that type.
    pub(crate) fn make(ct: GamelogChangeType) -> Option<Self> {
        const IDENT: GRFIdentifier = GRFIdentifier {
            grfid: 0,
            md5sum: [0; crate::md5::MD5_HASH_BYTES],
        };
        Some(match ct {
            GamelogChangeType::GLCT_MODE => Self::Mode(LoggedChangeMode {
                mode: 0,
                landscape: LandscapeType::Temperate,
            }),
            GamelogChangeType::GLCT_REVISION => Self::Revision(LoggedChangeRevision {
                text: Vec::new(),
                newgrf: 0,
                slver: 0,
                modified: 0,
            }),
            GamelogChangeType::GLCT_OLDVER => Self::OldVersion(LoggedChangeOldVersion {
                r#type: 0,
                version: 0,
            }),
            GamelogChangeType::GLCT_SETTING => Self::SettingChanged(LoggedChangeSettingChanged {
                name: Vec::new(),
                oldval: 0,
                newval: 0,
            }),
            GamelogChangeType::GLCT_GRFADD => Self::GRFAdd(IDENT),
            GamelogChangeType::GLCT_GRFREM => Self::GRFRemoved(LoggedChangeGRFRemoved { grfid: 0 }),
            GamelogChangeType::GLCT_GRFCOMPAT => Self::GRFChanged(IDENT),
            GamelogChangeType::GLCT_GRFPARAM => {
                Self::GRFParameterChanged(LoggedChangeGRFParameterChanged { grfid: 0 })
            }
            GamelogChangeType::GLCT_GRFMOVE => Self::GRFMoved(LoggedChangeGRFMoved {
                grfid: 0,
                offset: 0,
            }),
            GamelogChangeType::GLCT_GRFBUG => Self::GRFBug(LoggedChangeGRFBug {
                data: 0,
                grfid: 0,
                bug: GRFBug::VehLength,
            }),
            GamelogChangeType::GLCT_EMERGENCY => Self::EmergencySave,
            _ => return None,
        })
    }
}

/// `LoggedAction`: contains information about one logged action that caused at least one logged
/// change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoggedAction {
    /// Logged changes in this action
    pub(crate) change: Vec<LoggedChange>,
    /// Type of action. A savegame with a table header can hold any byte here.
    pub(crate) at: GamelogActionType,
    /// Tick when it happened
    pub(crate) tick: u64,
}

/// `GamelogInternalData`: the logged actions.
#[derive(Debug)]
pub(crate) struct GamelogInternalData {
    pub(crate) action: Vec<LoggedAction>,
}
