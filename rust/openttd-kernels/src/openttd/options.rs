/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The command line of `openttd.cpp`: `CreateOptions`, the option loop of `openttd_main`,
//! `ShowHelp`, `WriteSavegameInfo` and `ParseResolution`.

use super::startup::AfterNewGrfScan;
use super::startup_services;
use crate::base_media_base::Set;
use crate::base_media_graphics::GraphicsSet;
use crate::base_media_music::MusicSet;
use crate::base_media_sounds::SoundsSet;
use crate::byte_strings::array_as_hex;
use crate::debug::{Bytes, dump_debug_facility_names, format, set_debug_string};
use crate::fileio_type::{
    AbstractFileType, DetailedFileType, FiosType, SaveLoadOperation, Subdirectory,
};
use crate::fios::{
    clear_load_check_data, fios_get_heightmap_list_callback, fios_get_savegame_list_callback,
    fios_get_scenario_list_callback, load_check_data,
};
use crate::genworld::GENERATE_NEW_SEED;
use crate::geometry_type::Dimension;
use crate::integer::parse_integer;
use crate::newgrf_config::GRFConfigFlag;
use crate::openttd::SwitchMode;
use crate::os::show_info;
use crate::saveload::SaveOrLoadResult;
use crate::saveload::control::{Operation, file_to_saveload, save_or_load};
use crate::script_info::ScriptInfoKind;
use crate::script_scanner::console_list;
use crate::services::ByteSpan;
use crate::session::{Outcome, Session, set_switch_mode, switch_mode};
use crate::settings::config::CONFIG_FILE;
use crate::stdio::{self, fs2ottd, ottd2fs};
use crate::strings_func::get_string;
use crate::strings_type::{StringID, StringParameterData};
use crate::timer_game_calendar::CalendarYear;
use openttd_core::getoptdata::{GetOpt, GetOptData, OptionData, OptionDataType};
use openttd_core::string_consumer::StringConsumer;

/// What the command line asks for: the locals of `openttd_main` that its options set.
#[derive(Default)]
pub(super) struct Options {
    /// `musicdriver`.
    pub(super) musicdriver: Vec<u8>,
    /// `sounddriver`.
    pub(super) sounddriver: Vec<u8>,
    /// `videodriver`.
    pub(super) videodriver: Vec<u8>,
    /// `blitter`.
    pub(super) blitter: Vec<u8>,
    /// `graphics_set`.
    pub(super) graphics_set: Vec<u8>,
    /// `sounds_set`.
    pub(super) sounds_set: Vec<u8>,
    /// `music_set`.
    pub(super) music_set: Vec<u8>,
    /// `resolution`, whose width is 0 without a valid `-r`.
    pub(super) resolution: Dimension,
    /// `dedicated`.
    pub(super) dedicated: bool,
    /// `only_local_path`.
    pub(super) only_local_path: bool,
    /// `scanner`: what the first scan of the `NewGRF`s starts.
    pub(super) scanner: Box<AfterNewGrfScan>,
}

/// What the command line comes to.
pub(super) enum Parsed {
    /// The game starts.
    Start(Options),
    /// `openttd_main` returns this.
    Return(i32),
}

/// `CreateOptions`: all the options that `OpenTTD` supports. Each option is always a single
/// character with no, an optional or a required value.
fn create_options() -> Vec<OptionData> {
    let mut options = Vec::new();
    let mut add = |r#type, letters: &[u8]| {
        options.extend(letters.iter().map(|&c| OptionData {
            r#type,
            id: c,
            shortname: c,
            longname: b"",
        }));
    };
    /* Options that require a parameter. */
    add(OptionDataType::ODF_HAS_VALUE, b"GIMSbcmnpqrstv");

    /* Options with an optional parameter. */
    add(OptionDataType::ODF_OPTIONAL_VALUE, b"Ddg");

    /* Options without a parameter. */
    add(OptionDataType::ODF_NO_VALUE, b"QXehx");
    #[cfg(not(windows))]
    add(OptionDataType::ODF_NO_VALUE, b"f");

    options
}

/// `fmt::print(stderr, ...)` of a formatted line.
fn print_error(line: &[u8]) {
    stdio::print(stdio::stderr(), line);
}

/// `ShowInfo` puts output to stderr, but version information should go to stdout; this is the only
/// exception.
fn print_version_information(text: &[u8]) {
    if cfg!(windows) {
        show_info(text);
    } else {
        stdio::print(stdio::stdout(), &[text, b"\n"].concat());
    }
}

/// `ParseInteger(value)`: the `uint32_t`, if the text is one.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the bits of the uint32_t that ParseInteger returns"
)]
fn parse_u32(value: &[u8]) -> Option<u32> {
    parse_integer(value, 10, 32, false).map(|value| value as u32)
}

/// `FS2OTTD(std::filesystem::path(OTTD2FS(name)).extension())`: the filename from its last dot,
/// which neither starts it nor is all of `..`. [`std::path::Path`] gives a path that ends in a
/// separator the name before it, and drops the dot of `a.`, so this splits the name itself.
fn extension(name: &[u8]) -> Vec<u8> {
    let mut name = fs2ottd(ottd2fs(name).as_os_str());
    let start = filename_start(&name);
    let filename = &name[start..];
    // On Windows a colon starts the name of a data stream, which the extension leaves out.
    let stream = filename.iter().position(|&c| cfg!(windows) && c == b':');
    let filename = &filename[..stream.unwrap_or(filename.len())];
    match filename.iter().rposition(|&c| c == b'.') {
        Some(dot) if dot != 0 && filename != b".." => filename[dot..].to_vec(),
        _ => {
            name.clear();
            name
        }
    }
}

/// Where the filename of a path starts: after its last separator, and on Windows after its root
/// name, a drive (`C:`) or a server (`\\\\server`).
fn filename_start(name: &[u8]) -> usize {
    let is_separator = |&c: &u8| c == b'/' || (cfg!(windows) && c == b'\\');
    let start = name.iter().rposition(is_separator).map_or(0, |at| at + 1);
    match name {
        [drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => start.max(2),
        [a, b, _, ..] if cfg!(windows) && start == 2 && is_separator(a) && is_separator(b) => {
            name.len()
        }
        _ => start,
    }
}

/// `ParseResolution`: extract the resolution from the given string. `None`, after a message, when it
/// is not valid.
fn parse_resolution(s: &[u8]) -> Option<Dimension> {
    let mut consumer = StringConsumer::new(s);
    let width = consumer.try_read_integer_base::<u32>(10);
    let valid = consumer.read_if(b"x");
    let height = consumer.try_read_integer_base::<u32>(10);
    let (Some(width), true, Some(height), false) =
        (width, valid, height, consumer.any_bytes_left())
    else {
        show_info(&format(format_args!("Invalid resolution '{}'", Bytes(s))));
        return None;
    };

    Some(Dimension {
        width: width.max(64),
        height: height.max(64),
    })
}

/// `case 'e'`. Allow for '-e' before or after '-g'.
fn start_editor() {
    match switch_mode() {
        SwitchMode::SM_MENU => set_switch_mode(SwitchMode::SM_EDITOR),
        SwitchMode::SM_LOAD_GAME => set_switch_mode(SwitchMode::SM_LOAD_SCENARIO),
        SwitchMode::SM_START_HEIGHTMAP => set_switch_mode(SwitchMode::SM_LOAD_HEIGHTMAP),
        _ => {}
    }
}

/// `case 'g'` with the name of a file.
fn start_file(name: &[u8]) {
    file_to_saveload(|file| file.name = crate::industrytype::NativeVec::from_vec(name.to_vec()));

    let extension = &extension(name);
    let (mut ft, _) = fios_get_savegame_list_callback(SaveLoadOperation::SLO_LOAD, name, extension);
    if ft == FiosType::FIOS_TYPE_INVALID {
        (ft, _) = fios_get_scenario_list_callback(SaveLoadOperation::SLO_LOAD, name, extension);
    }
    if ft == FiosType::FIOS_TYPE_INVALID {
        (ft, _) = fios_get_heightmap_list_callback(SaveLoadOperation::SLO_LOAD, name, extension);
    }

    /* Allow for '-e' before or after '-g'. */
    let editor = switch_mode() == SwitchMode::SM_EDITOR;
    match ft.r#abstract {
        AbstractFileType::FT_SAVEGAME | AbstractFileType::FT_SCENARIO => {
            set_switch_mode(if editor {
                SwitchMode::SM_LOAD_SCENARIO
            } else {
                SwitchMode::SM_LOAD_GAME
            });
        }
        AbstractFileType::FT_HEIGHTMAP => set_switch_mode(if editor {
            SwitchMode::SM_LOAD_HEIGHTMAP
        } else {
            SwitchMode::SM_START_HEIGHTMAP
        }),
        _ => {}
    }

    file_to_saveload(|file| file.set_mode(ft, SaveLoadOperation::SLO_LOAD));
}

/// `case 'q'`: what `openttd_main` returns after it wrote about the savegame `name`.
fn show_savegame(exe: &[u8], only_local_path: bool, name: &[u8]) -> i32 {
    determine_paths(exe, only_local_path);
    if name.is_empty() {
        return 1;
    }

    let (_, title) =
        fios_get_savegame_list_callback(SaveLoadOperation::SLO_LOAD, name, &extension(name));

    clear_load_check_data();
    let res = save_or_load(
        name,
        Operation::Check,
        DetailedFileType::DFT_GAME_FILE,
        Subdirectory::SAVE_DIR,
        false,
    );
    let (error, error_msg) = load_check_data(|data| (data.error, data.error_msg.to_vec()));
    let has_errors = error != StringID::INVALID_STRING_ID;
    if res != SaveOrLoadResult::SL_OK || has_errors {
        print_error(b"Failed to open savegame\n");
        if has_errors {
            (startup_services().initialize_language_packs)(); // A language pack is needed for GetString()
            let mut text = get_string(error, [StringParameterData::String(&error_msg)]);
            text.push(b'\n');
            print_error(&text);
        }
        return 1;
    }

    write_savegame_info(&title);
    0
}

/// `WriteSavegameInfo`.
#[expect(unsafe_code, reason = "a borrow of the list's configurations")]
fn write_savegame_info(name: &[u8]) {
    let mut last_ottd_rev = 0;
    let mut ever_modified = 0;
    let mut removed_newgrfs = false;

    crate::gamelog::info(&mut last_ottd_rev, &mut ever_modified, &mut removed_newgrfs);

    let mut message = format(format_args!(
        "Name:         {}\nSavegame ver: {}\nNewGRF ver:   0x{last_ottd_rev:08X}\nModified:     {ever_modified}\n",
        Bytes(name),
        crate::saveload::version().to_underlying(),
    ));

    if removed_newgrfs {
        message.extend_from_slice(b"NewGRFs have been removed\n");
    }

    message.extend_from_slice(b"NewGRFs:\n");
    load_check_data(|data| {
        for &c in &data.grfconfig {
            // SAFETY: The list owns its live configurations; the borrow ends with the entry.
            let c = unsafe { &*c };
            let md5sum = if c.flags.test(GRFConfigFlag::Compatible) {
                &c.original_md5sum
            } else {
                &c.ident.md5sum
            };
            message.extend(format(format_args!(
                "{:08X} {} {}\n",
                c.ident.grfid.swap_bytes(),
                Bytes(&array_as_hex(md5sum)),
                Bytes(&c.filename)
            )));
        }
    });

    print_version_information(&message);
}

/// `DeterminePaths(exe, only_local_path)`.
pub(super) fn determine_paths(exe: &[u8], only_local_path: bool) {
    crate::fileio_func::paths::determine_paths_of_build(exe, only_local_path, super::path_setup());
}

/// The options that `ShowHelp` lists before what the game found.
const HELP: &str = concat!(
    "\n",
    "\n",
    "Command line options:\n",
    "  -v drv              = Set video driver (see below)\n",
    "  -s drv              = Set sound driver (see below)\n",
    "  -m drv              = Set music driver (see below)\n",
    "  -b drv              = Set the blitter to use (see below)\n",
    "  -r res              = Set resolution (for instance 800x600)\n",
    "  -h                  = Display this help text\n",
    "  -t year             = Set starting year\n",
    "  -d [[fac=]lvl[,...]]= Debug mode\n",
    "  -e                  = Start Editor\n",
    "  -g [savegame|scenario|heightmap] = Start new/savegame/scenario/heightmap immediately\n",
    "  -G seed             = Set random seed\n",
    "  -n host[:port][#company]= Join network game\n",
    "  -p password         = Password to join server\n",
    "  -D [host][:port]    = Start dedicated server\n",
);
/// The option between the two halves of the list, which Windows does not have.
const HELP_FORK: &str = if cfg!(windows) {
    ""
} else {
    "  -f                  = Fork into the background (dedicated only)\n"
};
/// The rest of the list.
const HELP_END: &str = concat!(
    "  -I graphics_set     = Force the graphics set (see below)\n",
    "  -S sounds_set       = Force the sounds set (see below)\n",
    "  -M music_set        = Force the music set (see below)\n",
    "  -c config_file      = Use 'config_file' instead of 'openttd.cfg'\n",
    "  -x                  = Never save configuration changes to disk\n",
    "  -X                  = Don't use global folders to search for files\n",
    "  -q savegame         = Write some information about the savegame and exit\n",
    "  -Q                  = Don't scan for/load NewGRF files on startup\n",
    "  -QQ                 = Disable NewGRF scanning/loading entirely\n",
    "\n",
);

/// `ShowHelp`: show the help message when someone passed a wrong parameter.
fn show_help(session: &Session<'_>) -> Outcome {
    let revision = crate::rev::revision(session.services().shared()).revision();
    let mut str = [b"OpenTTD ", revision, b"\n"].concat();
    for part in [HELP, HELP_FORK, HELP_END] {
        str.extend_from_slice(part.as_bytes());
    }

    /* List the graphics packs */
    str.extend(GraphicsSet::media().get_sets_list());

    /* List the sounds packs */
    str.extend(SoundsSet::media().get_sets_list());

    /* List the music packs */
    str.extend(MusicSet::media().get_sets_list());

    /* List the drivers */
    str.extend(crate::driver::get_drivers_info());

    /* List the blitters */
    str.extend(crate::blitter::get_blitters_info(crate::blitter::services()).into_bytes());

    /* List the debug facilities. */
    str.extend(dump_debug_facility_names().into_bytes());

    /* We need to initialize the AI, so it finds the AIs */
    session.script(crate::ai::initialize)?;
    str.extend(console_list(ScriptInfoKind::AI_INFO, true));
    session.script(|unwind| crate::ai::uninitialize(unwind, true))?;

    /* We need to initialize the GameScript, so it finds the GSs */
    session.script(crate::game::initialize)?;
    str.extend(console_list(ScriptInfoKind::GAME_INFO, true));
    session.script(|unwind| crate::game::uninitialize(unwind, true))?;

    print_version_information(&str);
    Ok(())
}

impl Options {
    /// `case 'D'`.
    fn dedicated_server(&mut self, address: &[u8]) {
        self.musicdriver = b"null".to_vec();
        self.sounddriver = b"null".to_vec();
        self.videodriver = b"dedicated".to_vec();
        self.blitter = b"null".to_vec();
        self.dedicated = true;
        set_debug_string(b"net=4", show_info);
        if !address.is_empty() {
            let port = &mut self.scanner.dedicated_port;
            self.scanner.dedicated_host =
                crate::network_internal::parse_full_connection_string(address, port, None).to_vec();
        }
    }

    /// The options that set one of these members.
    fn assign(&mut self, option: u8, opt: &[u8]) {
        let member = match option {
            b'I' => &mut self.graphics_set,
            b'S' => &mut self.sounds_set,
            b'M' => &mut self.music_set,
            b'm' => &mut self.musicdriver,
            b's' => &mut self.sounddriver,
            b'v' => &mut self.videodriver,
            b'b' => &mut self.blitter,
            b'n' => &mut self.scanner.connection_string, // host:port#company parameter
            b'p' => &mut self.scanner.join_server_password,
            _ => return,
        };
        *member = opt.to_vec();
    }

    /// One turn of the loop over the options that go on with the start.
    #[expect(unsafe_code, reason = "assigns the configuration file's name")]
    fn option(&mut self, option: u8, opt: &[u8]) {
        match option {
            b'D' => self.dedicated_server(opt),
            b'f' => crate::dedicated::set_dedicated_forks(true),
            b'r' => {
                if let Some(resolution) = parse_resolution(opt) {
                    self.resolution = resolution;
                }
            }
            b't' => match parse_u32(opt) {
                Some(value) => {
                    self.scanner.startyear = CalendarYear::from_base(value.cast_signed());
                }
                None => print_error(&format(format_args!(
                    "Invalid start year: {}\n",
                    Bytes(opt)
                ))),
            },
            b'd' => {
                #[cfg(windows)]
                crate::os::create_console();
                if !opt.is_empty() {
                    set_debug_string(opt, show_info);
                }
            }
            b'e' => start_editor(),
            b'g' if !opt.is_empty() => start_file(opt),
            b'g' => {
                set_switch_mode(SwitchMode::SM_NEWGAME);
                /* Give a random map if no seed has been given */
                if self.scanner.generation_seed == GENERATE_NEW_SEED {
                    self.scanner.generation_seed = crate::random_func::interactive_random();
                }
            }
            b'Q' => crate::newgrf_config::skip_newgrf_scanning_once_more(),
            b'G' => match parse_u32(opt) {
                Some(value) => self.scanner.generation_seed = value,
                None => print_error(&format(format_args!(
                    "Invalid generation seed: {}\n",
                    Bytes(opt)
                ))),
            },
            // SAFETY: The static is serialized, and the argument is not of it.
            b'c' => unsafe {
                crate::owned_bytes::assign(CONFIG_FILE.get(), ByteSpan::of(opt));
            },
            b'x' => self.scanner.save_config = false,
            b'X' => self.only_local_path = true,
            _ => self.assign(option, opt),
        }
    }
}

/// One command line argument, in the caller's memory.
#[repr(transparent)]
pub(super) struct Argument(ByteSpan);

impl AsRef<[u8]> for Argument {
    #[expect(unsafe_code, reason = "a slice over the caller's live argument")]
    fn as_ref(&self) -> &[u8] {
        // SAFETY: Only `openttd_rust_main` makes one, whose contract keeps the bytes live.
        unsafe { self.0.bytes() }
    }
}

/// The start of `openttd_main` up to its options' end: parse `arguments`, the first of which names
/// the program.
pub(super) fn parse(session: &Session<'_>, arguments: &[Argument]) -> Outcome<Parsed> {
    let exe = arguments[0].as_ref();
    let mut parsed = Options::default();

    let options = create_options();
    let mut mgo = GetOptData::new(&arguments[1..], &options);

    let end = loop {
        match mgo.get_opt() {
            GetOpt::Option(b'q') => {
                let status = show_savegame(exe, parsed.only_local_path, mgo.opt);
                return Ok(Parsed::Return(status));
            }
            GetOpt::Option(option) if option != b'h' => parsed.option(option, mgo.opt),
            end => break end,
        }
    };

    if end != GetOpt::End || !mgo.arguments.is_empty() {
        /* Either the user typed '-h', they made an error, or they added unrecognized command line arguments.
         * In all cases, print the help, and exit.
         *
         * The next two functions are needed to list the graphics sets. We can't do them earlier
         * because then we cannot show it on the debug console as that hasn't been configured yet. */
        determine_paths(exe, parsed.only_local_path);
        super::startup::scan_base_sets();
        GraphicsSet::media().find_sets();
        SoundsSet::media().find_sets();
        MusicSet::media().find_sets();
        show_help(session)?;

        /* Return zero when asked to print help, and 1 for all other cases. */
        return Ok(Parsed::Return(i32::from(end != GetOpt::Option(b'h'))));
    }
    Ok(Parsed::Start(parsed))
}

#[cfg(test)]
mod tests {
    use super::{extension, parse_resolution, parse_u32};
    use crate::geometry_type::Dimension;

    /// A side below 64 becomes 64, which no scenario can show: the original's title screen ends in
    /// an assertion on such a screen.
    #[test]
    fn a_resolution_has_sides_of_64_or_more() {
        for (text, width, height) in [
            (&b"640x480"[..], 640, 480),
            (b"63x480", 64, 480),
            (b"640x0", 640, 64),
        ] {
            assert_eq!(parse_resolution(text), Some(Dimension { width, height }));
        }
    }

    /// `std::filesystem::path::extension`.
    #[test]
    fn an_extension_is_the_filenames_last_dot_and_what_follows() {
        for (name, expected) in [
            ("a.sav", ".sav"),
            ("a.b/c", ""),
            ("a.b.scn", ".scn"),
            (".sav", ""),
            ("..", ""),
            ("a.", "."),
            ("a.sav/", ""),
        ] {
            assert_eq!(extension(name.as_bytes()), expected.as_bytes(), "{name}");
        }
    }

    /// As above, of the names with a colon or a backslash that only Windows splits.
    #[cfg(windows)]
    #[test]
    fn a_root_name_and_a_data_stream_are_not_in_the_filename() {
        for (name, expected) in [
            ("C:.sav", ""),
            ("C:a.sav", ".sav"),
            ("C:\\a.b\\c", ""),
            ("a.sav:b.scn", ".sav"),
            ("\\\\server.sav", ""),
            ("\\\\server\\a.sav", ".sav"),
        ] {
            assert_eq!(extension(name.as_bytes()), expected.as_bytes(), "{name}");
        }
    }

    /// The year and the seed keep the bits of `uint32_t`, and take no sign and no more than it.
    #[test]
    fn a_number_is_an_unsigned_one_of_32_bits() {
        assert_eq!(parse_u32(b"4294967295"), Some(u32::MAX));
        assert_eq!(parse_u32(b" 1950 "), Some(1950));
        assert_eq!(parse_u32(b"-1"), None);
        assert_eq!(parse_u32(b"4294967296"), None);
    }
}
