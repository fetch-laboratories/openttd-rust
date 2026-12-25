/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `gamelog.h` and `gamelog.cpp`: logging of fundamental changes to the game, and printing the
//! log.
//!
//! The log is process-wide. Contract: every access holds the game-state mutex, but for two
//! kinds of caller.
//!
//! - [`stop_any_action`] also runs on the save thread, when a threaded save fails. It loads
//!   the action type alone and touches nothing else while no action is active.
//! - The crash handler reads the log and logs the emergency savegame. The log, and the state it
//!   names, may be damaged or in the middle of a change, and reading it can crash again, as in
//!   the original. On Unix a `longjmp` then leaves the entry, so what an entry holds is memory
//!   alone. On Windows the native handler catches the second crash but not a panic. So nothing
//!   here takes a lock or marks the log as in use, and nothing indexes it with a check of its
//!   own. [`test_emergency`] runs before a second crash can be caught at all: it only walks the
//!   records.
//!
//! No borrow of the log spans a call to a service: a body reads one record, ends the borrow and
//! takes the next record by its index.

use crate::settings_type::settings_game;
use std::collections::BTreeMap;

use crate::bitmath_func::gb;
use crate::console_func::iconsole_print;
use crate::console_type::CC_WARNING;
use crate::debug::{Bytes, debug, format};
use crate::game_state::GameState;
use crate::gamelog_internal::{
    GamelogActionType, GamelogInternalData, LoggedAction, LoggedChange, LoggedChangeGRFBug,
    LoggedChangeGRFMoved, LoggedChangeGRFParameterChanged, LoggedChangeGRFRemoved,
    LoggedChangeMode, LoggedChangeOldVersion, LoggedChangeRevision, LoggedChangeSettingChanged,
};
use crate::md5::MD5Hash;
use crate::newgrf_config::{
    FindGRFConfigMode, GRFBug, GRFConfig, GRFConfigFlag, GRFConfigList, GRFIdentifier, GRFStatus,
    find_grf_config, grfconfig, list_at, list_len,
};
use crate::raw_field::{read_field, write_field};
use crate::rev::{RevisionVariables, revision};
use crate::saveload::{SaveLoadVersion, SavegameType};
use crate::services::{ByteSpan, Services};
use crate::services_assert::{native_assert, not_reached};

/// `Gamelog`: the log and the action in progress. The action's changes go to the last action of
/// the log once it is there.
struct Gamelog {
    data: GamelogInternalData,
    /// The type of the action in progress.
    action_type: GamelogActionType,
    /// `current_action != nullptr`: the action in progress has a change, and so a place in the
    /// log.
    has_current_action: bool,
}

/// `_gamelog`: Gamelog instance.
static GAMELOG: GameState<Gamelog> = GameState::new(Gamelog {
    data: GamelogInternalData { action: Vec::new() },
    action_type: GamelogActionType::GLAT_NONE,
    has_current_action: false,
});

/// `_gamelog.action_type`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
fn action_type() -> GamelogActionType {
    read_field!(GAMELOG.get(), action_type)
}

/// `_gamelog.data`, for the savegame's chunk.
#[expect(unsafe_code, reason = "the address of the serialized log")]
pub(crate) fn data() -> *mut GamelogInternalData {
    // SAFETY: The static is live; this takes a member's address only.
    unsafe { &raw mut (*GAMELOG.get()).data }
}

/// The logged actions.
#[expect(unsafe_code, reason = "a borrow of the serialized log")]
fn actions<'a>() -> &'a [LoggedAction] {
    // SAFETY: The module's contract: no caller holds the borrow across a call that logs.
    unsafe { &(*data()).action }
}

/// Every logged change, in order.
fn changes<'a>() -> impl Iterator<Item = &'a LoggedChange> {
    actions().iter().flat_map(|la| &la.change)
}

/// Return the revision string for the current client version, for use in gamelog.
fn get_gamelog_revision_string(rev: &RevisionVariables) -> Vec<u8> {
    if rev.is_released_version() {
        return rev.revision().to_vec();
    }

    /* Prefix character indication revision status */
    native_assert!(rev.revision_modified < 3);
    // g = "git", u = "unknown", m = "modified"
    let prefix = b"gum".get(usize::from(rev.revision_modified));
    let mut text = vec![prefix.copied().unwrap_or_default()];
    text.extend_from_slice(rev.revision_hash());
    text
}

/// `StartAction`: stores information about new action, but doesn't allocate it. Action is
/// allocated only when there is at least one change.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn start_action(at: GamelogActionType) {
    // do not allow starting new action without stopping the previous first
    native_assert!(action_type() == GamelogActionType::GLAT_NONE);
    write_field!(GAMELOG.get(), action_type, at);
}

/// `StopAction`: stops logging of any changes.
#[expect(unsafe_code, reason = "accesses of the serialized global")]
pub(crate) fn stop_action() {
    // nobody should try to stop if there is no action in progress
    native_assert!(action_type() != GamelogActionType::GLAT_NONE);

    let print = read_field!(GAMELOG.get(), has_current_action);

    write_field!(GAMELOG.get(), has_current_action, false);
    write_field!(GAMELOG.get(), action_type, GamelogActionType::GLAT_NONE);

    if print {
        print_debug(5);
    }
}

/// `StopAnyAction`: [`stop_action`] if an action is in progress.
fn stop_any_action() {
    if action_type() != GamelogActionType::GLAT_NONE {
        stop_action();
    }
}

/// `Reset`: resets and frees all memory allocated - used before loading or starting a new game.
#[expect(unsafe_code, reason = "accesses of the serialized global")]
fn reset() {
    native_assert!(action_type() == GamelogActionType::GLAT_NONE);
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (*data()).action.clear() };
    write_field!(GAMELOG.get(), has_current_action, false);
}

/// `GRFPresence`: information about the presence of a Grf at a certain point during gamelog
/// history.
///
/// Note about missing Grfs: changes to missing Grfs are not logged including manual removal of
/// the Grf. So if the gamelog tells a Grf is missing we do not know whether it was re-added or
/// completely removed at some later point.
struct GRFPresence {
    /// `GRFConfig`, if known
    gc: *const GRFConfig,
    /// Grf was missing during some gameload in the past
    was_missing: bool,
}

impl GRFPresence {
    /// `GRFPresence(gc)`.
    const fn new(gc: *const GRFConfig) -> Self {
        Self {
            gc,
            was_missing: false,
        }
    }
}

/// `GrfIDMapping`. Only looked up by ID, so its order shows nowhere; a hash map would ask the
/// system for random bytes, also in the crash handler.
type GrfIDMapping = BTreeMap<u32, GRFPresence>;

/// `fmt::format_to(output_iterator, format, ...)`.
macro_rules! format_to {
    ($output:expr, $($arg:tt)+) => {
        $output.extend_from_slice(&format(format_args!($($arg)+)))
    };
}

/// The filename of a config of the scanned list.
#[expect(unsafe_code, reason = "a live config of the scanned list")]
fn filename<'a>(gc: *const GRFConfig) -> Bytes<'a> {
    // SAFETY: The configuration's contract; the caller formats the name at once.
    Bytes(unsafe { &(*gc).filename })
}

/// `AddGrfInfo`: adds the GRF ID, checksum and filename if found to the output: `md5sum` to
/// print, if known, and the config `gc`, if known.
fn add_grf_info(output: &mut Vec<u8>, grfid: u32, md5sum: Option<&MD5Hash>, gc: *const GRFConfig) {
    let id = grfid.swap_bytes();
    if let Some(md5sum) = md5sum {
        let checksum = crate::byte_strings::array_as_hex(md5sum);
        format_to!(output, "GRF ID {id:08X}, checksum {}", Bytes(&checksum));
    } else {
        format_to!(output, "GRF ID {id:08X}");
    }

    if gc.is_null() {
        let gc = find_grf_config(grfid, FindGRFConfigMode::FGCM_ANY, None, 0);
        if gc.is_null() {
            format_to!(output, ", unknown GRF");
        } else {
            let name = filename(gc);
            format_to!(output, ", filename: {name} (matches GRFID only)");
        }
    } else {
        format_to!(output, ", filename: {} (md5sum matches)", filename(gc));
    }
}

/// The text of a change to a GRF that was never added.
const NEVER_ADDED: &[u8] = b". Gamelog inconsistency: GrfID was never added!";

/// The known config of `grfid`, and whether the GRF is in `grf_names`.
fn known_config(grf_names: &GrfIDMapping, grfid: u32) -> (*const GRFConfig, bool) {
    grf_names
        .get(&grfid)
        .map_or((std::ptr::null(), false), |gm| (gm.gc, true))
}

/// `AddGrfInfo` of `grfid` as `grf_names` knows it, and the inconsistency if it does not.
fn add_known_grf_info(output: &mut Vec<u8>, grf_names: &GrfIDMapping, grfid: u32) {
    let (gc, known) = known_config(grf_names, grfid);
    add_grf_info(output, grfid, None, gc);
    if !known {
        output.extend_from_slice(NEVER_ADDED);
    }
}

/// Text messages for various logged actions
const LA_TEXT: [&str; GamelogActionType::GLAT_END.to_underlying() as usize] = [
    "new game started",
    "game loaded",
    "GRF config changed",
    "cheat was used",
    "settings changed",
    "GRF bug triggered",
    "emergency savegame",
];

impl LoggedChangeRevision {
    /// The game was loaded in a different version than before.
    fn format_to(&self, output: &mut Vec<u8>) {
        format_to!(
            output,
            "Revision text changed to {}, savegame version {}, ",
            Bytes(&self.text),
            self.slver
        );

        match self.modified {
            0 => format_to!(output, "not "),
            1 => format_to!(output, "maybe "),
            _ => {}
        }

        format_to!(
            output,
            "modified, _openttd_newgrf_version = 0x{:08x}",
            self.newgrf
        );
    }
}

impl LoggedChangeOldVersion {
    /// The game was loaded from before 0.7.0-beta1.
    fn format_to(&self, output: &mut Vec<u8>) {
        const SGT_OTTD: u32 = SavegameType::SGT_OTTD.to_underlying() as u32;
        const SGT_TTO: u32 = SavegameType::SGT_TTO.to_underlying() as u32;
        const SGT_TTD: u32 = SavegameType::SGT_TTD.to_underlying() as u32;
        const SGT_TTDP1: u32 = SavegameType::SGT_TTDP1.to_underlying() as u32;
        const SGT_TTDP2: u32 = SavegameType::SGT_TTDP2.to_underlying() as u32;

        format_to!(output, "Conversion from ");
        match self.r#type {
            SGT_OTTD => format_to!(
                output,
                "OTTD savegame without gamelog: version {}, {}",
                gb(self.version, 8, 16),
                gb(self.version, 0, 8)
            ),
            SGT_TTO => format_to!(output, "TTO savegame"),
            SGT_TTD => format_to!(output, "TTD savegame"),
            SGT_TTDP1 | SGT_TTDP2 => {
                format_to!(
                    output,
                    "TTDP savegame, {} format",
                    if self.r#type == SGT_TTDP1 {
                        "old"
                    } else {
                        "new"
                    }
                );
                if self.version != 0 {
                    format_to!(
                        output,
                        ", TTDP version {}.{}.{}.{}",
                        gb(self.version, 24, 8),
                        gb(self.version, 20, 4),
                        gb(self.version, 16, 4),
                        gb(self.version, 0, 16)
                    );
                }
            }
            _ => not_reached(),
        }
    }
}

impl LoggedChange {
    /// `FormatTo`: the change's line, printed inside an action of `action_type` after the
    /// changes that left `grf_names`.
    fn format_to(
        &self,
        output: &mut Vec<u8>,
        grf_names: &mut GrfIDMapping,
        action_type: GamelogActionType,
    ) {
        match self {
            /* Changing landscape, or going from scenario editor to game or back. */
            Self::Mode(lc) => format_to!(
                output,
                "New game mode: {} landscape: {}",
                lc.mode,
                lc.landscape.to_underlying()
            ),
            Self::Revision(lc) => lc.format_to(output),
            Self::OldVersion(lc) => lc.format_to(output),
            /* A setting with the SettingFlag::NoNetwork flag got changed; these settings usually affect NewGRFs, such as road side or wagon speed limits. */
            Self::SettingChanged(lc) => format_to!(
                output,
                "Setting changed: {} : {} -> {}",
                Bytes(&lc.name),
                lc.oldval,
                lc.newval
            ),
            /* A NewGRF got added to the game, either at the start of the game (never an issue), or later on when it could be an issue. */
            Self::GRFAdd(lc) => {
                let exact = FindGRFConfigMode::FGCM_EXACT;
                let gc = find_grf_config(lc.grfid, exact, Some(&lc.md5sum), 0);
                format_to!(output, "Added NewGRF: ");
                add_grf_info(output, lc.grfid, Some(&lc.md5sum), gc);
                let previous = grf_names.insert(lc.grfid, GRFPresence::new(gc));
                if previous.is_some_and(|gm| !gm.was_missing) {
                    format_to!(output, ". Gamelog inconsistency: GrfID was already added!");
                }
            }
            /* A NewGRF got removed from the game, either manually or by it missing when loading the game. */
            Self::GRFRemoved(lc) => {
                if action_type == GamelogActionType::GLAT_LOAD {
                    format_to!(output, "Missing NewGRF: ");
                    add_known_grf_info(output, grf_names, lc.grfid);
                    /* Missing grfs on load are not removed from the configuration */
                    if let Some(gm) = grf_names.get_mut(&lc.grfid) {
                        gm.was_missing = true;
                    }
                } else {
                    format_to!(output, "Removed NewGRF: ");
                    add_known_grf_info(output, grf_names, lc.grfid);
                    grf_names.remove(&lc.grfid);
                }
            }
            /* Another version of the same NewGRF got loaded. */
            Self::GRFChanged(lc) => {
                let exact = FindGRFConfigMode::FGCM_EXACT;
                let gc = find_grf_config(lc.grfid, exact, Some(&lc.md5sum), 0);
                format_to!(output, "Compatible NewGRF loaded: ");
                add_grf_info(output, lc.grfid, Some(&lc.md5sum), gc);
                if grf_names.insert(lc.grfid, GRFPresence::new(gc)).is_none() {
                    output.extend_from_slice(NEVER_ADDED);
                }
            }
            /* A parameter of a NewGRF got changed after the game was started. */
            Self::GRFParameterChanged(lc) => {
                format_to!(output, "GRF parameter changed: ");
                add_known_grf_info(output, grf_names, lc.grfid);
            }
            /* The order of NewGRFs got changed, which might cause some other NewGRFs to behave differently. */
            Self::GRFMoved(lc) => {
                format_to!(
                    output,
                    "GRF order changed: {:08X} moved {} places {}",
                    lc.grfid.swap_bytes(),
                    lc.offset.wrapping_abs(),
                    if lc.offset >= 0 { "down" } else { "up" }
                );
                add_known_grf_info(output, grf_names, lc.grfid);
            }
            /* A specific bug in a NewGRF, that could cause wide spread problems, has been noted during the execution of the game. */
            Self::GRFBug(lc) => {
                native_assert!(lc.bug == GRFBug::VehLength);

                format_to!(
                    output,
                    "Rail vehicle changes length outside a depot: GRF ID {:08X}, internal ID 0x{:X}",
                    lc.grfid.swap_bytes(),
                    lc.data
                );
                add_known_grf_info(output, grf_names, lc.grfid);
            }
            /* At one point the savegame was made during the handling of a game crash.
             * The generic code already mentioned the emergency savegame, and there is no extra information to log. */
            Self::EmergencySave => {}
        }
    }
}

/// `Print`: prints active gamelog, each line with `proc`.
pub(crate) fn print(mut proc: impl FnMut(&[u8])) {
    let mut grf_names = GrfIDMapping::new();

    proc(b"---- gamelog start ----");

    let mut index = 0;
    while let Some((at, tick)) = actions().get(index).map(|la| (la.at, la.tick)) {
        native_assert!(at < GamelogActionType::GLAT_END);

        // Without the assertion the original reads past the texts.
        let text = LA_TEXT.get(usize::from(at.to_underlying()));
        proc(&format(format_args!(
            "Tick {tick}: {}",
            text.copied().unwrap_or_default()
        )));

        let mut change = 0;
        while let Some(lc) = actions().get(index).and_then(|la| la.change.get(change)) {
            let mut message = Vec::new();
            lc.format_to(&mut message, &mut grf_names, at);

            proc(&message);
            change += 1;
        }
        index += 1;
    }

    proc(b"---- gamelog end ----");
}

/// `PrintConsole`: print the gamelog data to the console.
fn print_console() {
    print(|s| iconsole_print(CC_WARNING, s));
}

/// `PrintDebug`: prints gamelog to debug output. Code is executed even when there will be no
/// output. It is called very seldom, so it doesn't matter that much. At least it gives more
/// uniform code...
pub(crate) fn print_debug(level: i32) {
    print(|s| debug!(gamelog, level, "{}", Bytes(s)));
}

/// `Change`: allocates a new `LoggedAction` if needed, and add the change when action is active.
#[expect(unsafe_code, reason = "accesses of the serialized global")]
fn change(s: &Services, change: LoggedChange) {
    if !read_field!(GAMELOG.get(), has_current_action) {
        let at = action_type();
        if at == GamelogActionType::GLAT_NONE {
            return;
        }

        let tick = (s.tick_counter)();
        // SAFETY: The module's contract; the borrow ends with the statement.
        unsafe { &mut (*data()).action }.push(LoggedAction {
            change: Vec::new(),
            at,
            tick,
        });
        write_field!(GAMELOG.get(), has_current_action, true);
    }

    // SAFETY: The module's contract; the borrow ends with the statement.
    if let Some(current_action) = unsafe { &mut (*data()).action }.last_mut() {
        current_action.change.push(change);
    }
}

/// `Emergency`: logs a emergency savegame.
fn emergency(s: &Services) {
    /* Terminate any active action */
    stop_any_action();
    start_action(GamelogActionType::GLAT_EMERGENCY);
    change(s, LoggedChange::EmergencySave);
    stop_action();
}

/// `TestEmergency`: finds out if current game is a loaded emergency savegame.
fn test_emergency() -> bool {
    changes().any(|lc| matches!(lc, LoggedChange::EmergencySave))
}

/// `Revision`: logs a change in game revision.
fn log_revision(s: &Services) {
    let at = action_type();
    native_assert!(at == GamelogActionType::GLAT_START || at == GamelogActionType::GLAT_LOAD);

    let rev = revision(s);
    change(
        s,
        LoggedChange::Revision(LoggedChangeRevision {
            text: get_gamelog_revision_string(rev),
            newgrf: rev.newgrf_version,
            slver: SaveLoadVersion::SAVEGAME_VERSION.to_underlying(),
            modified: rev.revision_modified,
        }),
    );
}

/// `_game_mode` and `_settings_game.game_creation.landscape`, as a change records them.
fn current_mode() -> LoggedChangeMode {
    LoggedChangeMode {
        mode: crate::session::game_mode().to_underlying(),
        landscape: settings_game().game_creation.landscape.get(),
    }
}

/// `Mode`: logs a change in game mode (scenario editor or game).
fn log_mode(s: &Services) {
    let at = action_type();
    native_assert!(
        at == GamelogActionType::GLAT_START
            || at == GamelogActionType::GLAT_LOAD
            || at == GamelogActionType::GLAT_CHEAT
    );

    change(s, LoggedChange::Mode(current_mode()));
}

/// `Oldver`: logs loading from savegame without gamelog, a savegame of type `savegame_type`.
pub(crate) fn oldver(s: &Services, savegame_type: SavegameType) {
    native_assert!(action_type() == GamelogActionType::GLAT_LOAD);

    let version = if savegame_type == SavegameType::SGT_OTTD {
        crate::saveload::version_with_minor()
    } else {
        crate::saveload::oldloader::ttdp_version()
    };
    change(
        s,
        LoggedChange::OldVersion(LoggedChangeOldVersion {
            r#type: u32::from(savegame_type.to_underlying()),
            version,
        }),
    );
}

/// `Setting`: logs change in game settings. Only non-networksafe settings are logged.
fn setting(s: &Services, name: &[u8], oldval: i32, newval: i32) {
    native_assert!(action_type() == GamelogActionType::GLAT_SETTING);

    change(
        s,
        LoggedChange::SettingChanged(LoggedChangeSettingChanged {
            name: name.to_vec(),
            oldval,
            newval,
        }),
    );
}

/// `TestRevision`: finds out if current revision is different than last revision stored in the
/// savegame. Appends `GLCT_REVISION` when the revision string changed.
pub(crate) fn test_revision(s: &Services) {
    let current = revision(s);
    let mut rev = None;

    for lc in changes() {
        if let LoggedChange::Revision(lc) = lc {
            rev = Some(lc);
        }
    }

    let changed = rev.is_none_or(|rev| {
        rev.text != get_gamelog_revision_string(current)
            || rev.modified != current.revision_modified
            || rev.newgrf != current.newgrf_version
    });
    if changed {
        log_revision(s);
    }
}

/// `TestMode`: finds last stored game mode or landscape. Any change is logged.
pub(crate) fn test_mode(s: &Services) {
    let current = current_mode();
    let mut mode = None;

    for lc in changes() {
        if let LoggedChange::Mode(lc) = lc {
            mode = Some(lc);
        }
    }

    if mode != Some(&current) {
        log_mode(s);
    }
}

/// `GRFBug`: logs triggered GRF bug, with additional data.
fn grf_bug(s: &Services, grfid: u32, bug: GRFBug, data: u64) {
    native_assert!(action_type() == GamelogActionType::GLAT_GRFBUG);

    change(
        s,
        LoggedChange::GRFBug(LoggedChangeGRFBug { data, grfid, bug }),
    );
}

/// `GRFBugReverse`: logs GRF bug - rail vehicle has different length after reversing. Ensures
/// this is logged only once for each GRF and engine type. This check takes some time, but it is
/// called pretty seldom, so it doesn't matter that much (ideally it shouldn't be called at all).
/// `internal_id` is the internal ID of whatever's broken in the `NewGRF`. Returns true iff a
/// unique record was done.
pub(crate) fn grf_bug_reverse(s: &Services, grfid: u32, internal_id: u16) -> bool {
    let logged = LoggedChangeGRFBug {
        data: u64::from(internal_id),
        grfid,
        bug: GRFBug::VehLength,
    };
    for lc in changes() {
        if let LoggedChange::GRFBug(bug) = lc
            && *bug == logged
        {
            return false;
        }
    }

    start_action(GamelogActionType::GLAT_GRFBUG);
    grf_bug(s, grfid, GRFBug::VehLength, u64::from(internal_id));
    stop_action();

    true
}

/// `IsLoggableGrfConfig`: decides if GRF should be logged. Returns true iff GRF is not static
/// and is loaded.
fn is_loggable_grf_config(g: &GRFConfig) -> bool {
    !g.flags.test(GRFConfigFlag::Static) && g.status != GRFStatus::GCS_NOT_FOUND
}

/// `GRFRemove`: logs removal of a GRF.
pub(crate) fn grf_remove(s: &Services, grfid: u32) {
    let at = action_type();
    native_assert!(at == GamelogActionType::GLAT_LOAD || at == GamelogActionType::GLAT_GRF);

    change(
        s,
        LoggedChange::GRFRemoved(LoggedChangeGRFRemoved { grfid }),
    );
}

/// `GRFAdd`: logs adding of a GRF.
fn grf_add(s: &Services, newg: &GRFConfig) {
    let at = action_type();
    native_assert!(
        at == GamelogActionType::GLAT_LOAD
            || at == GamelogActionType::GLAT_START
            || at == GamelogActionType::GLAT_GRF
    );

    if !is_loggable_grf_config(newg) {
        return;
    }

    change(s, LoggedChange::GRFAdd(newg.ident));
}

/// `GRFCompatible`: logs loading compatible GRF (the same ID, but different MD5 hash).
pub(crate) fn grf_compatible(s: &Services, newg: GRFIdentifier) {
    let at = action_type();
    native_assert!(at == GamelogActionType::GLAT_LOAD || at == GamelogActionType::GLAT_GRF);

    change(s, LoggedChange::GRFChanged(newg));
}

/// `GRFMove`: logs changing GRF order. `offset` is how far it is moved, positive = moved down.
fn grf_move(s: &Services, grfid: u32, offset: i32) {
    native_assert!(action_type() == GamelogActionType::GLAT_GRF);

    change(
        s,
        LoggedChange::GRFMoved(LoggedChangeGRFMoved { grfid, offset }),
    );
}

/// `GRFParameters`: logs change in GRF parameters. Details about parameters changed are not
/// stored.
fn grf_parameters(s: &Services, grfid: u32) {
    native_assert!(action_type() == GamelogActionType::GLAT_GRF);

    change(
        s,
        LoggedChange::GRFParameterChanged(LoggedChangeGRFParameterChanged { grfid }),
    );
}

/// The configs of the live list `list`, which logging does not change.
#[expect(unsafe_code, reason = "live configs of a list (newgrf_config.rs)")]
fn configs<'a>(list: *const GRFConfigList) -> impl Iterator<Item = &'a GRFConfig> {
    // SAFETY: The configuration's contract; no caller changes the list or a config meanwhile.
    (0..list_len(list)).map(move |index| unsafe { &*list_at(list, index) })
}

/// `GRFAddList`: logs adding of list of GRFs. Useful when old savegame is loaded or when new
/// game is started.
pub(crate) fn grf_add_list(s: &Services, newg: *const GRFConfigList) {
    let at = action_type();
    native_assert!(at == GamelogActionType::GLAT_START || at == GamelogActionType::GLAT_LOAD);

    for c in configs(newg) {
        grf_add(s, c);
    }
}

/// `GRFUpdate`: compares two `NewGRF` lists and logs any change.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "GRFMove takes the int of a uint distance within a list of configs"
)]
fn grf_update(s: &Services, oldc: *const GRFConfigList, newc: *const GRFConfigList) {
    // `GenerateGRFList`.
    let generate = |grfc| configs(grfc).filter(|g| is_loggable_grf_config(g));
    let ol: Vec<&GRFConfig> = generate(oldc).collect();
    let nl: Vec<&GRFConfig> = generate(newc).collect();
    let find = |list: &[&GRFConfig], grfid| {
        let found = list.iter().position(|g| g.ident.grfid == grfid);
        found.unwrap_or(list.len())
    };

    let (mut o, mut n) = (0, 0);

    while o < ol.len() && n < nl.len() {
        let (og, ng) = (ol[o], nl[n]);

        if og.ident.grfid == ng.ident.grfid {
            if og.ident.md5sum != ng.ident.md5sum {
                /* md5sum changed, probably loading 'compatible' GRF */
                grf_compatible(s, ng.ident);
            }

            if og.param[..] != ng.param[..] {
                grf_parameters(s, og.ident.grfid);
            }

            o += 1;
            n += 1;
            continue;
        }

        let oi = find(&ol, ng.ident.grfid);
        if oi < o {
            /* GRF was moved, this change has been logged already */
            n += 1;
            continue;
        }
        if oi == ol.len() {
            /* GRF couldn't be found in the OLD list, GRF was ADDED */
            grf_add(s, ng);
            n += 1;
            continue;
        }
        let ni = find(&nl, og.ident.grfid);
        if ni < n {
            /* GRF was moved, this change has been logged already */
            o += 1;
            continue;
        }
        if ni == nl.len() {
            /* GRF couldn't be found in the NEW list, GRF was REMOVED */
            grf_remove(s, og.ident.grfid);
            o += 1;
            continue;
        }

        /* o < oi < ol->n
         * n < ni < nl->n */
        native_assert!(ni > n && ni < nl.len());
        native_assert!(oi > o && oi < ol.len());

        let ni = ni - n; // number of GRFs it was moved downwards
        let oi = oi - o; // number of GRFs it was moved upwards

        // prefer the one that is moved further
        if ni >= oi {
            /* GRF was moved down */
            grf_move(s, og.ident.grfid, ni as i32);
            o += 1;
        } else {
            grf_move(s, ng.ident.grfid, -(oi as i32));
            n += 1;
        }
    }

    // remaining GRFs were removed ...
    for og in &ol[o..] {
        grf_remove(s, og.ident.grfid);
    }
    // ... or added
    for ng in &nl[n..] {
        grf_add(s, ng);
    }
}

/// `InitializeGame`'s gamelog statements: the log of a new game.
fn start_new_game(s: &Services) {
    reset();
    start_action(GamelogActionType::GLAT_START);
    log_revision(s);
    log_mode(s);
    grf_add_list(s, grfconfig());
    stop_action();
}

/// `Info`: get some basic information from the given gamelog.
///
/// - `last_ottd_rev`: `OpenTTD` `NewGRF` version from the binary that saved the savegame last.
/// - `ever_modified`: max value of 'modified' from all binaries that ever saved this savegame.
/// - `removed_newgrfs`: set to true if any `NewGRFs` have been removed.
fn info(last_ottd_rev: &mut u32, ever_modified: &mut u8, removed_newgrfs: &mut bool) {
    for lc in changes() {
        match lc {
            LoggedChange::Revision(rev) => {
                *last_ottd_rev = rev.newgrf;
                *ever_modified = (*ever_modified).max(rev.modified);
            }
            LoggedChange::GRFRemoved(_) => *removed_newgrfs = true,
            _ => {}
        }
    }
}

/// `GetOverriddenIdentifier`: try to find the overridden GRF identifier of the given GRF, the
/// 'previous' version of `c`. Returns the GRF identifier or that of `c` if none could be found,
/// also with an empty log, whose last action the original reads all the same.
fn get_overridden_identifier(c: &GRFConfig) -> &GRFIdentifier {
    let Some(la) = actions().last() else {
        return &c.ident;
    };
    if la.at != GamelogActionType::GLAT_LOAD {
        return &c.ident;
    }

    for lc in &la.change {
        let LoggedChange::GRFChanged(grf) = lc else {
            continue;
        };

        if grf.grfid == c.ident.grfid {
            return grf;
        }
    }

    &c.ident
}

/// `_gamelog.StartAction(at)`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_start_action(at: GamelogActionType) {
    start_action(at);
}

/// `_gamelog.StopAction()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_stop_action() {
    stop_action();
}

/// `_gamelog.StopAnyAction()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_stop_any_action() {
    stop_any_action();
}

/// `_gamelog.Reset()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_reset() {
    reset();
}

/// `_gamelog.PrintConsole()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_print_console() {
    print_console();
}

/// `_gamelog.Emergency()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_emergency(s: &Services) {
    emergency(s);
}

/// `_gamelog.TestEmergency()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_test_emergency() -> u8 {
    test_emergency().into()
}

/// `_gamelog.Setting(name, oldval, newval)`.
///
/// # Safety
/// `name` spans readable bytes for the call.
#[expect(unsafe_code, reason = "an export over the caller's bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_gamelog_setting(
    s: &Services,
    name: ByteSpan,
    oldval: i32,
    newval: i32,
) {
    // SAFETY: The caller's contract.
    setting(s, unsafe { name.bytes() }, oldval, newval);
}

/// `_gamelog.StartNewGame()`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_start_new_game(s: &Services) {
    start_new_game(s);
}

/// `_gamelog.GRFUpdate(oldc, newc)`.
///
/// # Safety
/// Both are live config lists that nothing changes for the call.
#[expect(unsafe_code, reason = "an export over live lists")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_gamelog_grf_update(
    s: &Services,
    oldc: *const GRFConfigList,
    newc: *const GRFConfigList,
) {
    grf_update(s, oldc, newc);
}

/// `_gamelog.Info(last_ottd_rev, ever_modified, removed_newgrfs)`.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_info(
    last_ottd_rev: &mut u32,
    ever_modified: &mut u8,
    removed_newgrfs: &mut bool,
) {
    info(last_ottd_rev, ever_modified, removed_newgrfs);
}

/// `&_gamelog.GetOverriddenIdentifier(c)`: live until the log or the config next changes.
#[expect(unsafe_code, reason = "exports the entry under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gamelog_get_overridden_identifier(
    c: &GRFConfig,
) -> *const GRFIdentifier {
    get_overridden_identifier(c)
}

#[cfg(test)]
pub(crate) mod tests;
