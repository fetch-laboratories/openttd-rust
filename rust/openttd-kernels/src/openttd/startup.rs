/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `openttd_main` of `openttd.cpp` from the end of its options, and `AfterNewGRFScan`.

use super::options::{self, Options, Parsed};
use super::{shutdown, startup_services};
use crate::base_media_base::Set;
use crate::base_media_func::BaseMedia;
use crate::base_media_graphics::{BlitterType, GraphicsSet, INI_DATA, get_or_create_extra_config};
use crate::base_media_music::{BASE_MUSIC_INI_SET, MusicSet};
use crate::base_media_sounds::{BASE_SOUNDS_INI_SET, SoundsSet};
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug, format};
use crate::driver::{
    self, CUR_RESOLUTION, DriverType, INI_BLITTER, INI_MUSICDRIVER, INI_SOUNDDRIVER,
    INI_VIDEODRIVER, select_driver,
};
use crate::error::schedule_error_message;
use crate::error_func::user_error;
use crate::fileio_func::tar::tar_scanner_do_scan;
use crate::fileio_func::{TarScannerMode, TarScannerModes};
use crate::game_state::GameState;
use crate::genworld::{GENERATE_NEW_SEED, GenWorldMode, generate_world};
use crate::geometry_type::Dimension;
use crate::gfx_type::{FontSizes, Support8bpp};
use crate::industrytype::NativeVec;
use crate::network::network_available;
use crate::network_internal::NETWORK_BIND_LIST;
use crate::newgrf_config::{reset_grf_config, update_newgrf_config_palette};
use crate::openttd::{GameMode, SwitchMode};
use crate::raw_field::write_field;
use crate::session::{
    Outcome, Session, make_newgame_settings_live, set_game_mode, set_switch_mode, switch_mode,
};
use crate::settings::config::load_from_config;
use crate::settings_type::{settings_client, settings_newgame};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{StringID, StringParameterData};
use crate::table::strings::{
    STR_CONFIG_ERROR, STR_CONFIG_ERROR_INVALID_BASE_GRAPHICS_NOT_FOUND,
    STR_CONFIG_ERROR_INVALID_BASE_MUSIC_NOT_FOUND, STR_CONFIG_ERROR_INVALID_BASE_SOUNDS_NOT_FOUND,
};
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use crate::zoom_type::ZoomLevel;

/// `AfterNewGRFScan`: the statements to be executed after the `NewGRF` scan.
pub(crate) struct AfterNewGrfScan {
    /// The start year.
    pub(super) startyear: CalendarYear,
    /// Seed for the new game.
    pub(super) generation_seed: u32,
    /// Hostname for the dedicated server.
    pub(super) dedicated_host: Vec<u8>,
    /// Port for the dedicated server.
    pub(super) dedicated_port: u16,
    /// Information about the server to connect to.
    pub(super) connection_string: Vec<u8>,
    /// The password to join the server with.
    pub(super) join_server_password: Vec<u8>,
    /// The save config setting.
    pub(super) save_config: bool,
}

impl Default for AfterNewGrfScan {
    fn default() -> Self {
        Self {
            startyear: CalendarTime::INVALID_YEAR,
            generation_seed: GENERATE_NEW_SEED,
            dedicated_host: Vec::new(),
            dedicated_port: 0,
            connection_string: Vec::new(),
            join_server_password: Vec::new(),
            save_config: true,
        }
    }
}

impl AfterNewGrfScan {
    /// `OnNewGRFsScanned`.
    #[expect(unsafe_code, reason = "a store of the serialized bind list")]
    fn on_newgrfs_scanned(&self, session: &Session<'_>) -> Outcome {
        reset_grf_config(false);

        tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::Scenario));

        session.script(crate::ai::initialize)?;
        session.script(crate::game::initialize)?;

        /* We want the new (correct) NewGRF count to survive the loading. */
        let gui = &settings_client().gui;
        let last_newgrf_count = gui.last_newgrf_count.get();
        load_from_config(false);
        gui.last_newgrf_count.set(last_newgrf_count);
        /* Since the default for the palette might have changed due to
         * reading the configuration file, recalculate that now. */
        update_newgrf_config_palette();

        session.script(|unwind| crate::game::uninitialize(unwind, true))?;
        session.script(|unwind| crate::ai::uninitialize(unwind, true))?;
        crate::highscore::load_from_high_score();
        crate::hotkeys::load_hotkeys_from_config();
        crate::window::desc::load_from_config();

        /* We have loaded the config, so we may possibly save it. */
        crate::openttd::set_save_config(self.save_config);

        /* restore saved music and effects volumes */
        let music = &settings_client().music;
        crate::music_driver::instance().set_volume(music.music_vol.get());
        crate::mixer::set_effect_volume(music.effect_vol.get());

        if self.startyear != CalendarTime::INVALID_YEAR {
            crate::settings::iconsole_set_int_setting(
                b"game_creation.starting_year",
                self.startyear.base(),
            );
        }
        let game_creation = &settings_newgame().game_creation;
        game_creation.generation_seed.set(self.generation_seed);

        if !self.dedicated_host.is_empty() {
            let hosts = vec![NativeVec::from_vec(self.dedicated_host.clone())];
            // SAFETY: The static is serialized by the game-state mutex, and nothing views it.
            unsafe { *NETWORK_BIND_LIST.get() = NativeVec::from_vec(hosts) };
        }
        if self.dedicated_port != 0 {
            let network = &settings_client().network;
            network.server_port.set(self.dedicated_port);
        }

        /* initialize the ingame console */
        crate::console_func::iconsole_init();
        crate::window::installed::initialize_gui();
        session.exec_console(b"exec scripts/autoexec.scr 0")?;

        /* Make sure _settings is filled with _settings_newgame if we switch to a game directly */
        if switch_mode() != SwitchMode::SM_NONE {
            make_newgame_settings_live();
        }

        if network_available() && !self.connection_string.is_empty() {
            session.load_intro_game(true)?;
            set_switch_mode(SwitchMode::SM_NONE);

            let network = session.services().network();
            crate::network_lifecycle::connect_game(
                network,
                &self.connection_string,
                CompanyID::COMPANY_NEW_COMPANY,
                &self.join_server_password,
            );
        }
        Ok(())
    }
}

/// A copy of a string setting of the configuration file.
#[expect(unsafe_code, reason = "reads a string that C++ shares")]
fn ini_string(setting: &GameState<NativeVec<u8>>) -> Vec<u8> {
    // SAFETY: The game-state mutex serializes the setting; the borrow ends with the copy.
    unsafe { &*setting.get() }.to_vec()
}

/// The option's value, or without one that of the configuration file.
fn option_or_ini(option: Vec<u8>, setting: &GameState<NativeVec<u8>>) -> Vec<u8> {
    if option.is_empty() {
        ini_string(setting)
    } else {
        option
    }
}

/// `ScheduleErrorMessage` of `STR_CONFIG_ERROR` about a base set that is not there.
fn schedule_missing_set(string: StringID, name: &[u8]) {
    schedule_error_message(
        &get_encoded_string(STR_CONFIG_ERROR, &[]),
        &get_encoded_string(string, &[StringParameterData::String(name)]),
        false,
    );
}

/// `TarScanner::DoScan(TarScanner::Mode::Baseset)`.
pub(super) fn scan_base_sets() {
    tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::Baseset));
}

/// Limit width times height times bytes per pixel to fit a 32 bit integer, This way all internal
/// drawing routines work correctly. A resolution that has one component as 0 is treated as a marker
/// to auto-detect a good window size.
#[expect(unsafe_code, reason = "the resolution that C++ shares")]
fn limit_resolution(resolution: Dimension) {
    const LIMIT: u32 = u16::MAX as u32 / 2;
    // SAFETY: No game thread runs yet; the borrow ends with the function, which calls nothing.
    let cur_resolution = unsafe { &mut *CUR_RESOLUTION.get() };
    if resolution.width != 0 {
        *cur_resolution = resolution;
    }
    cur_resolution.width = cur_resolution.width.min(LIMIT);
    cur_resolution.height = cur_resolution.height.min(LIMIT);
}

/// Use the graphics set of the option or of the configuration file; an unknown one becomes an error
/// message.
#[expect(unsafe_code, reason = "reads the settings and the used set's config")]
fn select_graphics_set(mut graphics_set: Vec<u8>) {
    let media = GraphicsSet::media();
    media.find_sets();
    // SAFETY: The game-state mutex serializes the setting, which nothing here changes.
    let ini_data = unsafe { &*INI_DATA.get() };
    let valid_graphics_set = if !graphics_set.is_empty() {
        media.set_set_by_name(&graphics_set)
    } else if ini_data.shortname != 0 {
        graphics_set = ini_data.name.to_vec();
        let valid = media.set_set_by_shortname(ini_data.shortname);
        if valid && !ini_data.extra_params.is_empty() {
            let extra_cfg = get_or_create_extra_config(media.get_used_set());
            // SAFETY: The used set owns its live config; the borrow ends with the block.
            let extra_cfg = unsafe { &mut *extra_cfg };
            if extra_cfg.is_compatible(ini_data.extra_version) {
                extra_cfg.set_params(&ini_data.extra_params);
            }
        }
        valid
    } else if !ini_data.name.is_empty() {
        graphics_set = ini_data.name.to_vec();
        media.set_set_by_name(&graphics_set)
    } else {
        media.set_set(std::ptr::null()); // ignore error, continue to bootstrap GUI
        true
    };
    if !valid_graphics_set {
        media.set_set(std::ptr::null());

        schedule_missing_set(
            STR_CONFIG_ERROR_INVALID_BASE_GRAPHICS_NOT_FOUND,
            &graphics_set,
        );
    }
}

/// Activate the initial blitter.
///
/// This is only some initial guess, after `NewGRF`s have been loaded `SwitchNewGRFBlitter` may
/// switch to a different one.
/// - Never guess anything, if the user specified a blitter. (`_blitter_autodetected`)
/// - Use 32bpp blitter if baseset or 8bpp-support settings says so.
/// - Use 8bpp blitter otherwise.
#[expect(unsafe_code, reason = "reads the used set")]
fn select_blitter(blitter: Vec<u8>) {
    let select = |name: &[u8]| crate::blitter::select_blitter(name).is_some();

    debug!(misc, 1, "Loading blitter...");
    let blitter = option_or_ini(blitter, &INI_BLITTER);
    driver::set_blitter_autodetected(blitter.is_empty());
    // SAFETY: No set of a list is freed; the borrow makes no call.
    let used_set = unsafe { GraphicsSet::media().get_used_set().as_ref() };
    if (!blitter.is_empty()
        || (crate::gfx_func::screen::support8bpp() != Support8bpp::S8BPP_NONE
            && used_set.is_none_or(|set| set.blitter == BlitterType::BLT_8BPP))
        || !select(b"32bpp-anim"))
        && !select(&blitter)
    {
        user_error(&if blitter.is_empty() {
            b"Failed to autoprobe blitter".to_vec()
        } else {
            format(format_args!(
                "Failed to select requested blitter '{}'; does it exist?",
                Bytes(&blitter)
            ))
        });
    }
}

/// Use the sounds or music set of the option or of the configuration file: an unknown one becomes an
/// error message, and none at all ends the game.
fn select_audio_set<T: Set>(
    media: &'static BaseMedia<T>,
    option: Vec<u8>,
    ini_set: &GameState<NativeVec<u8>>,
    not_found: StringID,
) {
    media.find_sets();
    let name = option_or_ini(option, ini_set);
    if !media.set_set_by_name(&name) {
        if name.is_empty() || !media.set_set(std::ptr::null()) {
            user_error(&format(format_args!(
                "Failed to find a {0} set. Please acquire a {0} set for OpenTTD. See section 1.4 of README.md.",
                T::SET_TYPE
            )));
        }
        schedule_missing_set(not_found, &name);
    }
}

/// `HandleBootstrap` (`bootstrap_gui.cpp`): handle all procedures for bootstrapping `OpenTTD`
/// without a base graphics set.
///
/// Returns `Ok(true)` if a base set exists, otherwise `Ok(false)` (or terminates via
/// [`user_error`] when bootstrapping cannot run or fails to probe a graphics set).
fn handle_bootstrap(session: &Session<'_>) -> Outcome<bool> {
    if !GraphicsSet::media().get_used_set().is_null() {
        return Ok(true);
    }

    /* No user interface, bail out with an error. */
    if crate::blitter::current_blitter().screen_depth() != 0 {
        /* If there is no network or no non-sprite font, then there is nothing we can do. Go straight to failure. */
        #[cfg(any(windows, all(feature = "freetype", feature = "fontconfig")))]
        if network_available() {
            use crate::gfx_type::{Colours, PixelColour};
            use crate::palette_func::ColourShade;
            const OFFSETS: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0, 0, 0, 0x04, 0x08];

            /* First tell the game we're bootstrapping. */
            set_game_mode(GameMode::GM_BOOTSTRAP);

            /* Initialise the font cache. */
            crate::fontcache::spritefontcache::initialize_unicode_glyph_map();
            /* Next "force" finding a suitable non-sprite font as the local font is missing. */
            crate::strings::glyphs::check_for_missing_glyphs(None);

            /* Initialise the palette. The biggest step is 'faking' some recolour sprites.
             * This way the mauve and gray colours work and we can show the user interface. */
            crate::palette::gfx_init_palettes();
            for i in Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying() {
                let offset = OFFSETS[usize::from(i)];
                let colour = Colours::from_underlying(i);
                for j in
                    ColourShade::SHADE_BEGIN.to_underlying()..ColourShade::SHADE_END.to_underlying()
                {
                    crate::palette::set_colour_gradient(
                        colour,
                        ColourShade::from_underlying(j),
                        PixelColour {
                            p: offset.wrapping_add(j),
                        },
                    );
                }
            }

            /* Finally ask the question. */
            crate::window::installed::show_bootstrap_windows();

            /* Process the user events. */
            crate::video_driver::instance().main_loop(session)?;

            /* _exit_game is used to get out of the video driver's main loop.
             * In case GM_BOOTSTRAP is still set we did not exit it via the
             * "download complete" event, so it was a manual exit. Obey it. */
            let exited = crate::session::game_mode() == GameMode::GM_BOOTSTRAP;
            crate::openttd::set_exit_game(exited);
            if exited {
                return Ok(false);
            }

            /* Try to probe the graphics. Should work this time. */
            if GraphicsSet::media().set_set(std::ptr::null()) {
                /* Finally we can continue heading for the menu. */
                set_game_mode(GameMode::GM_MENU);
                return Ok(true);
            }
        }
        #[cfg(not(any(windows, all(feature = "freetype", feature = "fontconfig"))))]
        let _ = session;
    }

    /* Failure to get enough working to get a graphics set. */
    user_error(
        b"Failed to find a graphics set. Please acquire a graphics set for OpenTTD. See section 1.4 of README.md.",
    );
}

/// `openttd_main`: main entry point for this lovely game. `arguments` are the command line
/// arguments passed to the application, one or more. Returns 0 when there is no error, and where a
/// script or a load raised or a map save interrupts the shutdown: the owner of the native `frame`,
/// which holds the exception, goes on there.
pub(crate) fn openttd_main(
    s: &'static crate::session::Services,
    frame: *mut crate::session::Frame,
    arguments: &[&[u8]],
) -> i32 {
    run(&Session::new(s, frame), arguments).unwrap_or(0)
}

/// The body of [`openttd_main`].
#[expect(unsafe_code, reason = "a store to the screen")]
fn run(session: &Session<'static>, arguments: &[&[u8]]) -> Outcome<i32> {
    let s = session.services();
    let startup = startup_services();
    super::register_simulation_timers(s);
    super::autosave::register();

    crate::session::start_session_clock();

    crate::dedicated::set_dedicated_forks(false);

    set_game_mode(GameMode::GM_MENU);
    set_switch_mode(SwitchMode::SM_MENU);

    let options = match options::parse(session, arguments)? {
        Parsed::Start(options) => options,
        Parsed::Return(status) => return Ok(status),
    };
    let Options {
        musicdriver,
        sounddriver,
        videodriver,
        blitter,
        graphics_set,
        sounds_set,
        music_set,
        resolution,
        dedicated,
        only_local_path,
        scanner,
    } = options;

    options::determine_paths(arguments[0], only_local_path);
    scan_base_sets();

    if dedicated {
        debug!(
            net,
            3,
            "Starting dedicated server, version {}",
            Bytes(crate::rev::revision(s.shared()).revision())
        );
    }
    if crate::dedicated::dedicated_forks() && !dedicated {
        crate::dedicated::set_dedicated_forks(false);
    }

    /* We must fork here, or we'll end up without some resources we need (like sockets) */
    #[cfg(unix)]
    if crate::dedicated::dedicated_forks() {
        crate::dedicated::dedicated_fork();
    }

    load_from_config(true);

    limit_resolution(resolution);

    /* Assume the cursor starts within the game as not all video drivers
     * get an event that the cursor is within the window when it is opened.
     * Saying the cursor is there makes no visible difference as it would
     * just be out of the bounds of the window. */
    crate::gfx_func::cursor::cursor().in_window.set(true);

    /* enumerate language files */
    crate::language::initialize_language_packs();

    /* Initialize the font cache */
    crate::fontcache::load_font_caches(FontSizes::REQUIRED);

    /* This must be done early, since functions use the SetWindowDirty* calls */
    crate::window::opening::init_window_system();

    select_graphics_set(graphics_set);

    /* Initialize game palette */
    crate::palette::gfx_init_palettes();

    select_blitter(blitter);

    select_driver(
        &option_or_ini(videodriver, &INI_VIDEODRIVER),
        DriverType::DT_VIDEO,
    );

    /* Initialize the zoom level of the screen to normal */
    // SAFETY: No game thread runs yet; one store.
    write_field!(
        crate::gfx_func::screen::screen_address(),
        zoom,
        ZoomLevel::Min
    );

    /* The video driver is now selected, now initialise GUI zoom */
    crate::gfx_func::screen::update_gui_zoom();

    crate::social_integration::initialize_plugins(s.shared(), startup.allow_invalid_signature);
    crate::network_lifecycle::start_up(s.network()); // initialize network-core

    if !handle_bootstrap(session)? {
        shutdown::shutdown_game(session)?;
        return Ok(0);
    }

    crate::video_driver::instance().claim_mouse_pointer();

    select_audio_set(
        SoundsSet::media(),
        sounds_set,
        &BASE_SOUNDS_INI_SET,
        STR_CONFIG_ERROR_INVALID_BASE_SOUNDS_NOT_FOUND,
    );
    select_audio_set(
        MusicSet::media(),
        music_set,
        &BASE_MUSIC_INI_SET,
        STR_CONFIG_ERROR_INVALID_BASE_MUSIC_NOT_FOUND,
    );

    select_driver(
        &option_or_ini(sounddriver, &INI_SOUNDDRIVER),
        DriverType::DT_SOUND,
    );
    select_driver(
        &option_or_ini(musicdriver, &INI_MUSICDRIVER),
        DriverType::DT_MUSIC,
    );

    generate_world(session, GenWorldMode::GWM_EMPTY, 64, 64, true)?; // Make the viewport initialization happy
    session.load_intro_game(false)?;

    /* The NewGRF scan now has control over the scanner. */
    crate::session::request_newgrf_scan(Some(crate::session::ScanRequest::Rust(Box::new(
        move |session| scanner.on_newgrfs_scanned(session),
    ))));

    crate::video_driver::instance().main_loop(session)?;

    shutdown::post_main_loop(session)?;
    Ok(0)
}
