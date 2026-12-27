/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Load and save control, from `saveload.h` and `saveload.cpp`: `SaveOrLoad`, `SaveWithFilter`
//! and `LoadWithFilter` with what they call, the error of the last save or load, the names of
//! automatic saves, and `_file_to_saveload`.
//!
//! The table is bound for the process before `main`, because the command line can ask for a
//! preview. Every entry holds the game-state mutex or runs at startup, but for an emergency save
//! of a crash on the thread `ottd:savegame`, which [`wait_till_saved`] refuses before it reads
//! any game state. No borrow of a global spans a call.
//!
//! Where the original throws out of a save or load, [`sl_error`] does what `SlError` does and
//! the body returns [`Threw`]. The save thread returns its error instead, and [`finish_save`]
//! stores it.
#![deny(unsafe_code)]

use super::save_thread::{self, Job, Outcome, Start, start_save_thread};
use super::saveload_filter::{
    FileReader, FileWriter, LoadFilter, SAVEGAME_TAG_LZO, SAVELOAD_FORMATS, SaveFilter,
    SaveLoadError, SaveLoadFormat,
};
use super::{
    OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SAVEGAME_FORMAT, SL_STATUS_CORRUPT,
    SL_STATUS_NATIVE, SaveLoadAction, SaveLoadVersion, SaveOrLoadResult, SavegameType, Status,
    action, chunks, codec, dumper_close, dumper_open, dumper_take, reader_close, reader_open,
    set_minor_version, set_version, shared, version, version_before,
};
use crate::afterload::sequence::{Failure, after_load_game};
use crate::company_base::{self, is_valid_id};
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::{fio_fopen_file, sanitize_filename};
use crate::fileio_type::{
    AbstractFileType, DetailedFileType, FiosType, SaveLoadOperation, Subdirectory,
};
use crate::fios::{FiosItem, FiosNumberedSaveName, load_check_data};
use crate::game_state::{GameState, ServiceSlot};
use crate::gamelog;
use crate::gamelog_internal::GamelogActionType;
use crate::gfx_func::cursor::set_mouse_cursor_busy;
use crate::industrytype::NativeVec;
use crate::newgrf_config::{clear_grf_config_list, grfconfig, is_good_grf_config_list};
use crate::news_func::Sink;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::session::Session;
use crate::settings_type::settings_client;
use crate::statusbar_gui::StatusBarInvalidate;
use crate::strings::get_string_with_params;
use crate::strings_func::get_encoded_string;
use crate::strings_internal::StringParameter;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_CONFIG_ERROR, STR_CONFIG_ERROR_INVALID_SAVEGAME_COMPRESSION_ALGORITHM,
    STR_CONFIG_ERROR_INVALID_SAVEGAME_COMPRESSION_LEVEL, STR_ERROR_AUTOSAVE_FAILED,
    STR_ERROR_GAME_LOAD_FAILED, STR_ERROR_GAME_SAVE_FAILED, STR_ERROR_SAVE_STILL_IN_PROGRESS,
    STR_GAME_SAVELOAD_ERROR_BROKEN_INTERNAL_ERROR, STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE,
    STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE, STR_GAME_SAVELOAD_ERROR_PATCHPACK,
    STR_GAME_SAVELOAD_ERROR_TOO_NEW_SAVEGAME, STR_JUST_DATE_ISO, STR_JUST_DATE_LONG,
    STR_JUST_DATE_TINY, STR_NETWORK_ERROR_LOSTCONNECTION, STR_NULL, STR_SAVEGAME_DURATION_REALTIME,
    STR_SAVEGAME_NAME_DEFAULT, STR_SAVEGAME_NAME_SPECTATOR,
};
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::timer_game_economy::using_wallclock_units;
use crate::timer_game_tick::{TICKS_PER_SECOND, tick_counter};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;

crate::abi::shared_records! {
    fn abi_record;
    /// `FileToSaveLoad`: deals with the type of the savegame, independent of extension.
    #[derive(Debug, Default)]
    "OpenTTDFileToSaveLoad" ["file_to_saveload"] => pub struct FileToSaveLoad {
        /// File operation to perform.
        pub file_op: SaveLoadOperation => "SaveLoadOperation",
        /// File type.
        pub ftype: FiosType => "FiosType",
        /// Name of the file.
        pub name: NativeVec<u8> => "RustText",
        /// Internal name of the game.
        pub title: NativeVec<u8> => "RustEncodedText",
    }
}

/// `_file_to_saveload`: file to save or load in the openttd loop.
#[unsafe(export_name = "_file_to_saveload")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static FILE_TO_SAVELOAD: GameState<FileToSaveLoad> = GameState::new(FileToSaveLoad {
    file_op: SaveLoadOperation::SLO_CHECK,
    ftype: FiosType {
        r#abstract: AbstractFileType::FT_NONE,
        detailed: DetailedFileType::DFT_OLD_GAME_FILE,
    },
    name: NativeVec::new(),
    title: NativeVec::new(),
});

/// `_file_to_saveload`, for one access.
#[expect(unsafe_code, reason = "a borrow of the serialized global")]
pub(crate) fn file_to_saveload<R>(f: impl FnOnce(&mut FileToSaveLoad) -> R) -> R {
    // SAFETY: The module's contract; the borrow is local to `f`, which calls nothing that
    // reaches the global.
    f(unsafe { &mut *FILE_TO_SAVELOAD.get() })
}

impl FileToSaveLoad {
    /// `SetMode`: set the mode and file type of the file to save or load. `ft` is the file type
    /// and `fop` the file operation being performed.
    pub(crate) fn set_mode(&mut self, ft: FiosType, fop: SaveLoadOperation) {
        if ft.r#abstract == AbstractFileType::FT_INVALID
            || ft.r#abstract == AbstractFileType::FT_NONE
        {
            self.file_op = SaveLoadOperation::SLO_INVALID;
            self.ftype = FiosType::FIOS_TYPE_INVALID;
            return;
        }

        self.file_op = fop;
        self.ftype = ft;
    }

    /// `Set`: set the title of the file, its name and its mode, a load.
    pub(crate) fn set(&mut self, item: &FiosItem) {
        self.set_mode(item.r#type, SaveLoadOperation::SLO_LOAD);
        self.name = NativeVec::from_vec(item.name.to_vec());
        self.title = NativeVec::from_vec(item.title.to_vec());
    }
}

/// [`FileToSaveLoad::set_mode`] for its C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_file_to_saveload_set_mode(
    file: &mut FileToSaveLoad,
    r#abstract: AbstractFileType,
    detailed: DetailedFileType,
    fop: SaveLoadOperation,
) {
    file.set_mode(
        FiosType {
            r#abstract,
            detailed,
        },
        fop,
    );
}

/// [`FileToSaveLoad::set`] for its C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_file_to_saveload_set(file: &mut FileToSaveLoad, item: &FiosItem) {
    file.set(item);
}

/// `_savegame_type`: type of savegame we are loading.
static SAVEGAME_TYPE: GameState<SavegameType> = GameState::new(SavegameType::SGT_TTD);

/// `_savegame_type`.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn savegame_type() -> SavegameType {
    // SAFETY: The module's contract.
    unsafe { *SAVEGAME_TYPE.get() }
}

/// `_savegame_type = savegame_type`.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_savegame_type(savegame_type: SavegameType) {
    // SAFETY: The module's contract.
    unsafe { *SAVEGAME_TYPE.get() = savegame_type };
}

/// `_do_autosave`: are we doing an autosave at the moment?
#[unsafe(export_name = "_do_autosave")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static DO_AUTOSAVE: GameState<bool> = GameState::new(false);

/// `_sl.saveinprogress`: whether there is currently a save in progress.
static SAVE_IN_PROGRESS: GameState<bool> = GameState::new(false);

/// `_sl.saveinprogress`.
#[expect(unsafe_code, reason = "a load of the serialized global")]
fn save_in_progress() -> bool {
    // SAFETY: The module's contract.
    unsafe { *SAVE_IN_PROGRESS.get() }
}

/// `_sl.saveinprogress = in_progress`.
#[expect(unsafe_code, reason = "a store of the serialized global")]
fn set_save_in_progress(in_progress: bool) {
    // SAFETY: The module's contract.
    unsafe { *SAVE_IN_PROGRESS.get() = in_progress };
}

/// `_sl.error_str` and `_sl.extra_msg`: the translatable error message to show, and the error
/// message.
static LAST_ERROR: GameState<SaveLoadError> = GameState::new(SaveLoadError {
    string: StringID::from_base(0),
    extra_msg: Vec::new(),
});

/// The error of the last save or load, for one access.
#[expect(unsafe_code, reason = "a borrow of the serialized global")]
fn last_error<R>(f: impl FnOnce(&mut SaveLoadError) -> R) -> R {
    // SAFETY: The module's contract; the borrow is local to `f`, which formats or stores alone.
    f(unsafe { &mut *LAST_ERROR.get() })
}

static SERVICES: ServiceSlot<OpenTTDSaveLoadServices> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(super) fn services() -> &'static OpenTTDSaveLoadServices {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the table for the process.
pub(super) fn bind(services: &'static OpenTTDSaveLoadServices) {
    SERVICES.exchange(services);
}

/// [`bind`] during static initialization.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_bind(services: &'static OpenTTDSaveLoadServices) {
    bind(services);
}

/// Where the original throws out of a save or load. [`sl_error`] has done its part.
struct Threw;

/// `SlError`: error handler. Sets everything up to show an error message and to clean up the mess
/// of a partial savegame load. The caller returns what the original throws.
fn sl_error(error: SaveLoadError) -> Threw {
    /* Distinguish between loading into _load_check_data vs. normal save/load. */
    if action() == SaveLoadAction::SLA_LOAD_CHECK {
        load_check_data(|data| {
            data.error = error.string;
            data.error_msg = NativeVec::from_vec(error.extra_msg);
        });
    } else {
        last_error(|last| *last = error);
    }

    /* We have to nullptr all pointers here; we might be in a state where
     * the pointers are actually filled with indices, which means that
     * when we access them during cleaning the pool dereferences of
     * those indices will be made with segmentation faults as result. */
    if (action() == SaveLoadAction::SLA_LOAD || action() == SaveLoadAction::SLA_PTRS)
        && let Err(threw) = raise(chunks::null_pointers(services()))
    {
        return threw;
    }

    /* Logging could be active. */
    gamelog::stop_any_action();

    Threw
}

/// `SlError(string)`.
fn sl_error_string(string: StringID) -> Threw {
    sl_error(SaveLoadError::new(string, ""))
}

/// Raise the failure of the codec, if `status` is one.
fn raise(status: Status) -> Result<(), Threw> {
    status.map_err(|status: OpenTTDRustSaveLoadStatus| match status {
        SL_STATUS_CORRUPT => sl_error(codec(|c| c.error.clone())),
        SL_STATUS_NATIVE => {
            let s = services();
            (s.clear_exception)(s.native_exception);
            Threw
        }
        _ => Threw,
    })
}

/// `SlErrorCorrupt` for its C++ caller, which throws once this has returned.
///
/// # Safety
/// `msg` views live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_error_corrupt(msg: ByteSpan) {
    // SAFETY: This function's contract.
    sl_error(SaveLoadError::corrupt(unsafe { msg.bytes() }));
}

/// `ShowErrorMessage(summary_msg, detailed_msg, wl)`.
fn show_error(summary_msg: &EncodedString, detailed_msg: &EncodedString, wl: WarningLevel) {
    show_error_message(
        summary_msg,
        detailed_msg,
        wl,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `ClearSaveLoadState`: clear/free saveload state.
fn clear_save_load_state() {
    dumper_close();
    reader_close();
}

/// `ResetSaveloadData`: clear temporary data that is passed between various saveload phases.
fn reset_saveload_data() {
    super::order_sl::clear_old_orders();
    super::engine_sl::reset_temp_engine_data();
    crate::type_registry::clear_rail_type_label_list();
    crate::type_registry::clear_road_type_label_list();
    super::waypoint_sl::reset_old_waypoints();
    super::settings_sl::reset_settings();
}

/// `SaveFileStart`: update the gui accordingly when starting saving and set locks on saveload.
fn save_file_start() {
    set_mouse_cursor_busy(true);

    invalidate_status_bar(StatusBarInvalidate::SBI_SAVELOAD_START);
    set_save_in_progress(true);
}

/// `SaveFileDone`: update the gui accordingly when saving is done and release locks on saveload.
fn save_file_done() {
    set_mouse_cursor_busy(false);

    invalidate_status_bar(StatusBarInvalidate::SBI_SAVELOAD_FINISH);
    set_save_in_progress(false);
}

/// `InvalidateWindowData(WC_STATUS_BAR, 0, data)`.
fn invalidate_status_bar(data: StatusBarInvalidate) {
    invalidate_window_data(
        WindowClass::WC_STATUS_BAR,
        WindowNumber::from_base(0),
        i32::from(data.to_underlying()),
        false,
    );
}

/// `SetSaveLoadError`: set the error message from outside of the actual loading/saving of the
/// game (`AfterLoadGame` and friends). The extra message stays.
fn set_save_load_error(str: StringID) {
    last_error(|last| last.string = str);
}

/// `GetSaveLoadErrorType`: return the appropriate initial string for an error depending on
/// whether we are saving or loading.
pub(crate) fn get_save_load_error_type() -> EncodedString {
    get_encoded_string(
        if action() == SaveLoadAction::SLA_SAVE {
            STR_ERROR_GAME_SAVE_FAILED
        } else {
            STR_ERROR_GAME_LOAD_FAILED
        },
        &[],
    )
}

/// `GetSaveLoadErrorMessage`: return the description of the error.
pub(crate) fn get_save_load_error_message() -> EncodedString {
    last_error(|last| {
        get_encoded_string(last.string, &[StringParameterData::String(&last.extra_msg)])
    })
}

/// Print the error of the last save or load.
fn print_error() {
    /* Skip the "colour" character */
    let error_type = get_save_load_error_type().get_decoded_string();
    let message = get_save_load_error_message().get_decoded_string();
    debug!(
        sl,
        0,
        "{}{}",
        Bytes(error_type.get(3..).unwrap_or_default()),
        Bytes(&message)
    );
}

/// `SaveFileError`: show a gui message when saving has failed.
fn save_file_error() {
    show_error(
        &get_save_load_error_type(),
        &get_save_load_error_message(),
        WarningLevel::WL_ERROR,
    );
    save_file_done();
}

/// `GetSavegameFormat`: the format whose name, with a `:` and a compression level behind it,
/// is `full_name`, and the compression level to use. If empty it picks the best one with which
/// files can be written.
fn get_savegame_format(full_name: &[u8]) -> (&'static SaveLoadFormat, u8) {
    /* Find default savegame format, the highest one with which files can be written. */
    let def = SAVELOAD_FORMATS
        .iter()
        .rfind(|slf| slf.init_write.is_some())
        .expect("the format none is writeable in every build");

    if !full_name.is_empty() {
        /* Get the ":..." of the compression level out of the way */
        let mut parts = full_name.splitn(2, |&c| c == b':');
        let name = parts.next().unwrap_or_default();
        let complevel = parts.next();

        for slf in &SAVELOAD_FORMATS {
            if slf.init_write.is_some() && name == slf.name.as_bytes() {
                if let Some(complevel) = complevel {
                    /* Get the level and determine whether all went fine. */
                    let level = crate::integer::parse_integer(complevel, 10, 8, false)
                        .and_then(|level| u8::try_from(level).ok())
                        .filter(|level| {
                            (slf.min_compression..=slf.max_compression).contains(level)
                        });
                    if let Some(level) = level {
                        return (slf, level);
                    }
                    show_error(
                        &get_encoded_string(STR_CONFIG_ERROR, &[]),
                        &get_encoded_string(
                            STR_CONFIG_ERROR_INVALID_SAVEGAME_COMPRESSION_LEVEL,
                            &[StringParameterData::String(complevel)],
                        ),
                        WarningLevel::WL_CRITICAL,
                    );
                }
                return (slf, slf.default_compression);
            }
        }

        show_error(
            &get_encoded_string(STR_CONFIG_ERROR, &[]),
            &get_encoded_string(
                STR_CONFIG_ERROR_INVALID_SAVEGAME_COMPRESSION_ALGORITHM,
                &[
                    StringParameterData::String(name),
                    StringParameterData::String(def.name.as_bytes()),
                ],
            ),
            WarningLevel::WL_CRITICAL,
        );
    }
    (def, def.default_compression)
}

/// What `SlError` and the `catch` of `SaveFileToDisk` do with the error of a save that was
/// writing its file: whether to shout about it.
fn save_failed(error: &SaveLoadError) -> bool {
    last_error(|last| last.clone_from(error));

    /* Logging could be active. */
    gamelog::stop_any_action();

    /* We don't want to shout when saving is just
     * cancelled due to a client disconnecting. */
    if error.string == STR_NETWORK_ERROR_LOSTCONNECTION {
        return false;
    }
    print_error();
    true
}

/// The end of a threaded save, on the main side: what the thread of the original does with its
/// error, and the procedure that it leaves for `ProcessAsyncSaveFinish`, which is none when the
/// game was exiting.
fn finish_save(outcome: &Outcome) {
    let failed = matches!(&outcome.result, Err(error) if save_failed(error));
    if outcome.exiting {
        return;
    }
    if failed {
        save_file_error();
    } else {
        save_file_done();
    }
}

/// `ProcessAsyncSaveFinish`: handle async save finishes.
pub(crate) fn process_async_save_finish() {
    save_thread::process_save_thread(finish_save);
}

/// The caller is the save thread, which cannot wait for itself. Joining it throws in the
/// original.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OnSaveThread;

/// `WaitTillSaved`.
pub(crate) fn wait_till_saved() -> Result<(), OnSaveThread> {
    if save_thread::on_save_thread() {
        return Err(OnSaveThread);
    }
    save_thread::wait_for_save_thread(finish_save);
    Ok(())
}

/// `DoSave`: actually perform the saving of the savegame.
///
/// General tactics is to first save the game to memory, then write it to file using the writer,
/// either in threaded mode if possible, or single-threaded. `writer` is the filter to write the
/// savegame to, and `threaded` whether to try to perform the saving asynchronously.
fn do_save(writer: Box<dyn SaveFilter>, threaded: bool) -> Result<SaveOrLoadResult, Threw> {
    native_assert!(!save_in_progress());

    dumper_open();

    set_version(SaveLoadVersion::SAVEGAME_VERSION);

    super::misc_sl::save_viewport_before_save_game();
    raise(chunks::save_chunks(services()))?;

    save_file_start();

    let job = Job {
        dump: dumper_take(),
        writer,
        format: get_savegame_format(&savegame_format()),
    };
    Ok(write_save(job, threaded.then_some(START_THREAD)))
}

/// `StartNewThread`.
const START_THREAD: Start = |name, body| crate::thread::start_new_thread(name, body);

/// The end of `DoSave`: compress and write the savegame, on the thread that `start` starts, or
/// on the caller.
fn write_save(job: Job, start: Option<Start>) -> SaveOrLoadResult {
    let job = match start {
        Some(start) => match start_save_thread(job, start) {
            Ok(()) => return SaveOrLoadResult::SL_OK,
            Err(job) => job,
        },
        None => job,
    };
    if start.is_some() {
        debug!(
            sl,
            1, "Cannot create savegame thread, reverting to single-threaded mode..."
        );
    }

    let result = match job.run() {
        Ok(()) => SaveOrLoadResult::SL_OK,
        Err(error) => {
            if save_failed(&error) {
                save_file_error();
            } else {
                save_file_done();
            }
            SaveOrLoadResult::SL_ERROR
        }
    };
    save_file_done();

    result
}

/// `_savegame_format`, copied.
#[expect(unsafe_code, reason = "a borrow of the serialized setting")]
fn savegame_format() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (*SAVEGAME_FORMAT.get()).to_vec() }
}

/// `SaveWithFilter`: save the game using a (writer) filter. `threaded` is whether to try to
/// perform the saving asynchronously.
pub(crate) fn save_with_filter(writer: Box<dyn SaveFilter>, threaded: bool) -> SaveOrLoadResult {
    #[cfg(test)]
    let Some(writer) = testing::observe_save(writer) else {
        return SaveOrLoadResult::SL_OK;
    };
    shared(|s| s.action = SaveLoadAction::SLA_SAVE.0);
    do_save(writer, threaded).unwrap_or_else(|Threw| {
        clear_save_load_state();
        SaveOrLoadResult::SL_ERROR
    })
}

/// `DetermineSaveLoadFormat`: determines the `SaveLoadFormat` that is connected to the given tag.
///
/// When the given tag is known, that format is chosen and a check on the validity of the version
/// is performed. Otherwise a fallback to an ancient buggy format using LZO is chosen. `tag` is
/// the tag from the header describing the savegame compression/format, and `raw_version` the raw
/// version from the savegame header.
fn determine_save_load_format(
    lf: &mut dyn LoadFilter,
    tag: [u8; 4],
    raw_version: [u8; 4],
) -> Result<&'static SaveLoadFormat, Threw> {
    let find = |tag| SAVELOAD_FORMATS.iter().find(|fmt| fmt.tag == tag);
    if let Some(fmt) = find(tag) {
        /* Check version number */
        let [major_high, major_low, minor, _] = raw_version;
        set_version(SaveLoadVersion(u16::from_be_bytes([major_high, major_low])));
        /* Minor is not used anymore from version 18.0, but it is still needed
         * in versions before that (4 cases) which can't be removed easy.
         * Therefore it is loaded, but never saved (or, it saves a 0 in any scenario). */
        set_minor_version(minor);

        debug!(sl, 1, "Loading savegame version {}", version().0);

        /* Is the version higher than the current? */
        if version() > SaveLoadVersion::SAVEGAME_VERSION {
            return Err(sl_error_string(STR_GAME_SAVELOAD_ERROR_TOO_NEW_SAVEGAME));
        }
        if version() >= SaveLoadVersion::SLV_START_PATCHPACKS
            && version() <= SaveLoadVersion::SLV_END_PATCHPACKS
        {
            return Err(sl_error_string(STR_GAME_SAVELOAD_ERROR_PATCHPACK));
        }
        return Ok(fmt);
    }

    debug!(
        sl,
        0, "Unknown savegame type, trying to load it as the buggy format"
    );
    lf.reset();
    set_version(SaveLoadVersion::SL_MIN_VERSION);
    set_minor_version(0);

    /* Try to find the LZO savegame format; it uses 'OTTD' as tag. */
    /* Who removed the LZO savegame format definition? When built without LZO support,
     * the formats must still list it just without a method to read the file.
     * The caller of this function has to check for the existence of load function. */
    Ok(find(SAVEGAME_TAG_LZO).unwrap_or_else(|| not_reached()))
}

/// `DoLoad`: actually perform the loading of a "non-old" savegame. `reader` is the filter to read
/// the savegame from, and `session` the frame to load the game in, or `None` to perform the
/// checking ("preview") alone. `SL_REINIT` is to "unload" the game.
fn do_load(
    mut reader: Box<dyn LoadFilter>,
    session: Option<&Session<'_>>,
) -> Result<SaveOrLoadResult, Threw> {
    if session.is_none() {
        /* Clear previous check data */
        crate::fios::clear_load_check_data();
        /* Mark SL_LOAD_CHECK as supported for this savegame. */
        load_check_data(|data| data.checkable = true);
    }

    let mut hdr = [0; 8];
    if reader.read(&mut hdr).map_err(sl_error)? != hdr.len() {
        return Err(sl_error_string(STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE));
    }
    let [t0, t1, t2, t3, v0, v1, v2, v3] = hdr;

    /* see if we have any loader for this type. */
    let fmt = determine_save_load_format(&mut *reader, [t0, t1, t2, t3], [v0, v1, v2, v3])?;

    /* loader for this savegame type is not implemented? */
    let Some(init_load) = fmt.init_load else {
        return Err(sl_error(SaveLoadError::new(
            STR_GAME_SAVELOAD_ERROR_BROKEN_INTERNAL_ERROR,
            format!("Loader for '{}' is not available.", fmt.name),
        )));
    };

    reader_open(init_load(reader).map_err(sl_error)?);
    shared(|s| s.next_offs = 0);

    if let Some(session) = session {
        reset_saveload_data();

        /* Old maps were hardcoded to 256x256 and thus did not contain
         * any mapsize information. Pre-initialize to 256x256 to not to
         * confuse old games */
        initialize_game(session)?;

        gamelog::reset();

        if version_before(SaveLoadVersion::SLV_4) {
            /*
             * NewGRFs were introduced between 0.3,4 and 0.3.5, which both
             * shared savegame version 4. Anything before that 'obviously'
             * does not have any NewGRFs. Between the introduction and
             * savegame version 41 (just before 0.5) the NewGRF settings
             * were not stored in the savegame and they were loaded by
             * using the settings from the main menu.
             * So, to recap:
             * - savegame version  <  4:  do not load any NewGRFs.
             * - savegame version >= 41:  load NewGRFs from savegame, which is
             *                            already done at this stage by
             *                            overwriting the main menu settings.
             * - other savegame versions: use main menu settings.
             *
             * This means that users *can* crash savegame version 4..40
             * savegames if they set incompatible NewGRFs in the main menu,
             * but can't crash anymore for savegame version < 4 savegames.
             *
             * Note: this is done here because AfterLoadGame is also called
             * for TTO/TTD/TTDP savegames which have their own NewGRF logic.
             */
            clear_grf_config_list(grfconfig());
        }

        /* Load chunks and resolve references */
        raise(chunks::load_chunks(services()))?;
        raise(chunks::fix_pointers(services()))?;
    } else {
        /* Load chunks into _load_check_data.
         * No pools are loaded. References are not possible, and thus do not need resolving. */
        raise(chunks::load_check_chunks(services()))?;
    }

    clear_save_load_state();

    set_savegame_type(SavegameType::SGT_OTTD);

    if let Some(session) = session {
        return after_load(session);
    }

    /* The only part from AfterLoadGame() we need */
    let compatibility = is_good_grf_config_list(crate::fios::load_check_grfconfig());
    load_check_data(|data| data.grf_compatibility = compatibility);
    Ok(SaveOrLoadResult::SL_OK)
}

/// `InitializeGame(256, 256, true, true)`.
fn initialize_game(session: &Session<'_>) -> Result<(), Threw> {
    crate::misc::initialize_game(session, 256, 256, true, true).map_err(|()| {
        clear_script_exception(session);
        Threw
    })
}

/// Drop the exception that a script raised into the frame of `session`.
fn clear_script_exception(session: &Session<'_>) {
    (services().clear_exception)(session.script_unwind());
}

/// `AfterLoadGame()` with the game log's action around it.
fn after_load(session: &Session<'_>) -> Result<SaveOrLoadResult, Threw> {
    gamelog::start_action(GamelogActionType::GLAT_LOAD);

    /* After loading fix up savegame for any internal changes that
     * might have occurred since then. If it fails, load back the old game. */
    let result = match after_load_game(services().after_load(), session) {
        Ok(()) => SaveOrLoadResult::SL_OK,
        Err(Failure::ReturnFalse(string)) => {
            if string != STR_NULL {
                set_save_load_error(string);
            }
            SaveOrLoadResult::SL_REINIT
        }
        Err(Failure::Corrupt(message)) => {
            return Err(sl_error(SaveLoadError::corrupt(message.to_bytes())));
        }
        Err(Failure::Error(string)) => return Err(sl_error_string(string)),
        Err(Failure::Raised) => {
            clear_script_exception(session);
            return Err(Threw);
        }
    };

    gamelog::stop_action();
    Ok(result)
}

/// `LoadWithFilter`: load the game using a (reader) filter. `SL_REINIT` is to "unload" the game.
pub(crate) fn load_with_filter(
    session: &Session<'_>,
    reader: Box<dyn LoadFilter>,
) -> SaveOrLoadResult {
    shared(|s| s.action = SaveLoadAction::SLA_LOAD.0);
    do_load(reader, Some(session)).unwrap_or_else(|Threw| {
        clear_save_load_state();
        SaveOrLoadResult::SL_REINIT
    })
}

/// The operations of [`save_or_load`], of `SaveLoadOperation`.
#[derive(Clone, Copy)]
pub(crate) enum Operation<'a> {
    /// `SLO_CHECK`: load file for checking and/or preview.
    Check,
    /// `SLO_LOAD`: file is being loaded, in the frame of a session.
    Load(&'a Session<'a>),
    /// `SLO_SAVE`: file is being saved.
    Save,
}

/// The `DFT_OLD_GAME_FILE` load of `SaveOrLoad`: load a TTDLX or `TTDPatch` game.
fn load_old_game(session: &Session<'_>, filename: &[u8]) -> Result<SaveOrLoadResult, Threw> {
    reset_saveload_data();

    initialize_game(session)?; // set a mapsize of 256x256 for TTDPatch games or it might get confused

    /* TTD/TTO savegames have no NewGRFs, TTDP savegame have them
     * and if so a new NewGRF list will be made in LoadOldSaveGame.
     * Note: this is done here because AfterLoadGame is also called
     * for OTTD savegames which have their own NewGRF logic. */
    clear_grf_config_list(grfconfig());
    gamelog::reset();
    let error = super::oldloader::load_old_save_game(services().old_loader(), filename);
    if error != STR_NULL {
        set_save_load_error(error);
        return Ok(SaveOrLoadResult::SL_REINIT);
    }
    set_version(SaveLoadVersion::SL_MIN_VERSION);
    set_minor_version(0);
    after_load(session)
}

/// The body of `SaveOrLoad` that its `catch` covers.
fn open_and_run(
    filename: &[u8],
    fop: Operation<'_>,
    dft: DetailedFileType,
    sb: Subdirectory,
    mut threaded: bool,
) -> Result<SaveOrLoadResult, Threw> {
    /* Load a TTDLX or TTDPatch game */
    if let Operation::Load(session) = fop
        && dft == DetailedFileType::DFT_OLD_GAME_FILE
    {
        return load_old_game(session, filename);
    }

    native_assert!(dft == DetailedFileType::DFT_GAME_FILE);
    let (action, mode) = match fop {
        Operation::Check => (SaveLoadAction::SLA_LOAD_CHECK, b"rb"),
        Operation::Load(_) => (SaveLoadAction::SLA_LOAD, b"rb"),
        Operation::Save => (SaveLoadAction::SLA_SAVE, b"wb"),
    };
    shared(|s| s.action = action.0);

    let saving = matches!(fop, Operation::Save);
    let mut fh = fio_fopen_file(filename, mode, sb, None);

    /* Make it a little easier to load savegames from the console */
    for sb in [
        Subdirectory::SAVE_DIR,
        Subdirectory::BASE_DIR,
        Subdirectory::SCENARIO_DIR,
    ] {
        if fh.is_none() && !saving {
            fh = fio_fopen_file(filename, b"rb", sb, None);
        }
    }

    let Some(fh) = fh else {
        return Err(sl_error_string(if saving {
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_WRITEABLE
        } else {
            STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE
        }));
    };

    let session = match fop {
        Operation::Save => {
            // SAVE game
            debug!(
                desync,
                1,
                "save: {:08x}; {:02x}; {}",
                economy_date().base(),
                economy_date_fract(),
                Bytes(filename)
            );
            if !settings_client().gui.threaded_saves.get() {
                threaded = false;
            }

            return do_save(Box::new(FileWriter::new(fh)), threaded);
        }
        Operation::Load(session) => Some(session),
        Operation::Check => None,
    };

    /* LOAD game */
    debug!(desync, 1, "load: {}", Bytes(filename));
    do_load(Box::new(FileReader::new(fh)), session)
}

/// `SaveOrLoad`: main Save or Load function where the high-level saveload functions are handled.
/// It opens the savegame, selects format and checks versions.
///
/// `filename` is the name of the savegame being created/loaded; `fop` save or load mode, where
/// load can also be a TTD(Patch) game; `sb` the sub directory to save the savegame in; `threaded`
/// is true when threaded saving is allowed.
pub(crate) fn save_or_load(
    filename: &[u8],
    fop: Operation<'_>,
    dft: DetailedFileType,
    sb: Subdirectory,
    threaded: bool,
) -> SaveOrLoadResult {
    // The save thread, which crashed and is about to make its emergency save, reads no game state.
    if save_thread::on_save_thread() {
        return SaveOrLoadResult::SL_ERROR;
    }

    /* An instance of saving is already active, so don't go saving again */
    if save_in_progress()
        && matches!(fop, Operation::Save)
        && dft == DetailedFileType::DFT_GAME_FILE
        && threaded
    {
        /* if not an autosave, but a user action, show error message */
        if !do_autosave() {
            show_error(
                &get_encoded_string(STR_ERROR_SAVE_STILL_IN_PROGRESS, &[]),
                &EncodedString::default(),
                WarningLevel::WL_ERROR,
            );
        }
        return SaveOrLoadResult::SL_OK;
    }
    if wait_till_saved().is_err() {
        return SaveOrLoadResult::SL_ERROR;
    }

    open_and_run(filename, fop, dft, sb, threaded).unwrap_or_else(|Threw| {
        /* This code may be executed both for old and new save games. */
        clear_save_load_state();

        if !matches!(fop, Operation::Check) {
            print_error();
        }

        /* A saver/loader exception!! reinitialize all variables to prevent crash! */
        if matches!(fop, Operation::Load(_)) {
            SaveOrLoadResult::SL_REINIT
        } else {
            SaveOrLoadResult::SL_ERROR
        }
    })
}

/// `_do_autosave = autosave`.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_do_autosave(autosave: bool) {
    // SAFETY: The module's contract.
    unsafe { *DO_AUTOSAVE.get() = autosave };
}

/// `_do_autosave`.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn do_autosave() -> bool {
    // SAFETY: The module's contract.
    unsafe { *DO_AUTOSAVE.get() }
}

/// `SaveOrLoad(filename, SLO_SAVE, DFT_GAME_FILE, sb, threaded)`.
pub(crate) fn save_game(filename: &[u8], sb: Subdirectory, threaded: bool) -> SaveOrLoadResult {
    save_or_load(
        filename,
        Operation::Save,
        DetailedFileType::DFT_GAME_FILE,
        sb,
        threaded,
    )
}

/// [`save_or_load`] for the C++ callers, which save and preview alone.
///
/// # Safety
/// `filename` views live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_save_or_load(
    filename: ByteSpan,
    fop: SaveLoadOperation,
    dft: DetailedFileType,
    sb: Subdirectory,
    threaded: bool,
) -> u8 {
    let fop = match fop {
        SaveLoadOperation::SLO_CHECK => Operation::Check,
        SaveLoadOperation::SLO_SAVE => Operation::Save,
        _ => not_reached(),
    };
    // SAFETY: This function's contract. The copy keeps the name when the caller's bytes are of
    // a record that the operation changes.
    let filename = unsafe { filename.bytes() }.to_vec();
    save_or_load(&filename, fop, dft, sb, threaded).to_underlying()
}

/// `DoAutoOrNetsave`: create an autosave or netsave. `counter` is the counter variable to be used
/// for rotating the file name.
pub(crate) fn do_auto_or_netsave(counter: &mut FiosNumberedSaveName) {
    let gui = &settings_client().gui;
    let filename = if gui.keep_all_autosave.get() {
        [generate_default_save_name(), counter.extension()].concat()
    } else {
        counter.filename(gui.max_num_autosaves.get())
    };

    debug!(sl, 2, "Autosaving to '{}'", Bytes(&filename));
    if save_game(&filename, Subdirectory::AUTOSAVE_DIR, true) != SaveOrLoadResult::SL_OK {
        show_error(
            &get_encoded_string(STR_ERROR_AUTOSAVE_FAILED, &[]),
            &EncodedString::default(),
            WarningLevel::WL_ERROR,
        );
    }
}

/// `DoExitSave`: do a save when exiting the game (`_settings_client.gui.autosave_on_exit`).
pub(crate) fn do_exit_save() {
    save_game(b"exit.sav", Subdirectory::AUTOSAVE_DIR, true);
}

/// [`do_exit_save`] for its C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_do_exit_save() {
    do_exit_save();
}

/// `GenerateDefaultSaveName`: get the default name for a savegame *or* screenshot.
pub(crate) fn generate_default_save_name() -> Vec<u8> {
    let s = services().shared();
    /* Check if we have a name for this map, which is the name of the first
     * available company. When there's no company available we'll use
     * 'Spectator' as "company" name. */
    let mut cid = CompanyID::from_base((s.local_company)());
    if !is_valid_id(s, cid)
        && let Some(first) = company_base::iterate(s, 0).next()
    {
        cid = crate::company::CompanyRef(first).index();
    }

    let integer = |value: u64| StringParameter::from(StringParameterData::Integer(value));
    let string = |id: StringID| integer(u64::from(id.base()));

    /* We show the current game time differently depending on the timekeeping units used by this game. */
    let mut params = if using_wallclock_units(false) {
        /* Insert time played. */
        let play_time = tick_counter() / u64::from(TICKS_PER_SECOND.unsigned_abs());
        [
            integer(u64::from(cid.base())),
            string(STR_SAVEGAME_DURATION_REALTIME),
            integer(play_time / 60 / 60),
            integer((play_time / 60) % 60),
        ]
    } else {
        /* Insert current date */
        let format = match settings_client().gui.date_format_in_default_names.get() {
            0 => STR_JUST_DATE_LONG,
            1 => STR_JUST_DATE_TINY,
            2 => STR_JUST_DATE_ISO,
            _ => not_reached(),
        };
        [
            integer(u64::from(cid.base())),
            string(format),
            integer(i64::from(economy_date().base()).cast_unsigned()),
            StringParameter::from(StringParameterData::Empty),
        ]
    };

    /* Get the correct string (special string for when there's not company) */
    let name = if is_valid_id(s, cid) {
        STR_SAVEGAME_NAME_DEFAULT
    } else {
        STR_SAVEGAME_NAME_SPECTATOR
    };
    let mut filename = get_string_with_params(name, &mut params);
    sanitize_filename(&mut filename);
    filename
}

/// [`generate_default_save_name`] for its C++ callers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_generate_default_save_name(sink: Sink, target: *mut c_void) {
    let name = generate_default_save_name();
    sink(target, name.as_ptr(), name.len());
}

/// What the tests of the callers set.
#[cfg(test)]
pub(crate) mod testing {
    use crate::saveload::saveload_filter::SaveFilter;
    use std::cell::Cell;

    /// Have a save run, for which [`super::save_game`] does nothing in an autosave, and shows an
    /// error in any other.
    #[expect(unsafe_code, reason = "a store of the serialized global")]
    pub(crate) fn start_save() {
        // SAFETY: The module's contract.
        unsafe { *super::SAVE_IN_PROGRESS.get() = true };
    }

    /// What takes the writer of a save.
    type Observer = fn(Box<dyn SaveFilter>);

    thread_local! {
        static OBSERVER: Cell<Option<Observer>> = const { Cell::new(None) };
    }

    /// Give the writer of each [`super::save_with_filter`] to `observer`, in place of the game.
    pub(crate) fn observe_saves(observer: Observer) {
        OBSERVER.set(Some(observer));
    }

    /// The writer, unless an observer took it.
    pub(super) fn observe_save(writer: Box<dyn SaveFilter>) -> Option<Box<dyn SaveFilter>> {
        match OBSERVER.get() {
            Some(observer) => {
                observer(writer);
                None
            }
            None => Some(writer),
        }
    }

    /// The end of a save of nothing, on its thread.
    pub(crate) fn save_on_thread(writer: Box<dyn SaveFilter>) {
        super::dumper_open();
        super::save_file_start();
        let job = super::Job {
            dump: super::dumper_take(),
            writer,
            format: super::get_savegame_format(b"none"),
        };
        let result = super::write_save(job, Some(super::START_THREAD));
        assert_eq!(result, super::SaveOrLoadResult::SL_OK);
    }
}

#[cfg(test)]
mod tests;
