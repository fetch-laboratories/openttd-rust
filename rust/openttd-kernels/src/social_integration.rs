/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base implementation of social integration support (`social_integration.cpp`): the plugins,
//! their loading, and the events of the game they are told of. Loading a library stays native.
//!
//! Every entry runs under the game-state mutex, or at startup and shutdown, when no other thread
//! uses the plugins. A plugin keeps its address from its scan to [`shutdown`]: its library holds
//! pointers into it, and so does the settings window. A plugin's own functions and strings are
//! as its interface says ([`api_v1`]): live while its library is loaded. No borrow of the list or
//! of a plugin spans a call of a plugin's function.

mod api_v1;

use crate::byte_strings::strtolower;
use crate::debug::{Bytes, debug};
use crate::fileio_func::scan::{FileScanner, Scan};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::openttd::GameMode;
use crate::raw_field::{read_field, write_field};
use crate::services::{ByteSpan, Services as Shared};
use crate::services_assert::not_reached;
use crate::signature::validate_signature_file;
use api_v1::{Event, GetInfo, Init, InitResult, MapEvent, OpenTTDInfo, PluginApi, PluginInfo};
use std::collections::BTreeSet;
use std::ffi::{CStr, c_char, c_void};
use std::ops::ControlFlow;
use std::ptr::NonNull;

crate::abi::service_table! {
    fn abi_service_table;
    /// `LibraryLoader` of `library_loader.h`.
    "OpenTTDSocialIntegrationServices" ["social_integration"] => pub struct Services {
        /// `~LibraryLoader()` of a loaded library.
        pub close_library: extern "C" fn(*mut c_void),
        /// `LibraryLoader::GetFunction(symbol_name)` of a loaded library: null, with
        /// `GetLastError()` assigned to the last argument, a `RustVector<uint8_t>`, when
        /// `HasError()`.
        pub get_function: extern "C" fn(*mut c_void, ByteSpan, *mut c_void) -> *mut c_void,
        /// `LibraryLoader(filename)`: null, with `GetLastError()` as for `get_function`, when
        /// `HasError()`.
        pub open_library: extern "C" fn(ByteSpan, *mut c_void) -> *mut c_void,
        /// The shared table.
        pub shared: &'static Shared = &crate::test_tables::SHARED,
    }
}

/// `SocialIntegrationPlugin::State`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(u8);
impl State {
    /// The plugin is successfully loaded and running.
    pub(crate) const RUNNING: Self = Self(0);
    /// The plugin failed to initialize.
    pub(crate) const FAILED: Self = Self(1);
    /// The plugin failed to initialize because the Social Platform is not running.
    pub(crate) const PLATFORM_NOT_RUNNING: Self = Self(2);
    /// The plugin is unloaded upon request.
    pub(crate) const UNLOADED: Self = Self(3);
    /// Another plugin of the same Social Platform is already loaded.
    pub(crate) const DUPLICATE: Self = Self(4);
    /// The plugin does not support the current API version.
    pub(crate) const UNSUPPORTED_API: Self = Self(5);
    /// The signature of the plugin is invalid.
    pub(crate) const INVALID_SIGNATURE: Self = Self(6);
    /// A value outside the enumeration.
    #[cfg(test)]
    pub(crate) const UNLISTED: Self = Self(7);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `SocialIntegrationPlugin`: information of the plugin to be used by other parts of the
    /// codebase.
    #[derive(Debug)]
    "OpenTTDSocialIntegrationPlugin" ["social_integration"] => pub struct SocialIntegrationPlugin {
        /// Base path of the plugin.
        pub basepath: NativeVec<u8> => "RustVector<uint8_t>",
        /// Social platform this plugin is for.
        pub social_platform: NativeVec<u8> => "RustVector<uint8_t>",
        /// Name of the plugin.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Version of the plugin.
        pub version: NativeVec<u8> => "RustVector<uint8_t>",
        /// Result of the plugin's init function.
        pub state: State,
    }
}

/// A loaded library (`std::unique_ptr<LibraryLoader>` without an error), closed when dropped.
struct Library {
    handle: NonNull<c_void>,
    services: &'static Services,
}

impl Library {
    /// `LibraryLoader(filename)`, or its error.
    fn open(services: &'static Services, filename: &[u8]) -> Result<Self, NativeVec<u8>> {
        let mut error = NativeVec::<u8>::new();
        let target = (&raw mut error).cast();
        let handle = (services.open_library)(ByteSpan::of(filename), target);
        NonNull::new(handle)
            .map(|handle| Self { handle, services })
            .ok_or(error)
    }

    /// `GetFunction(symbol_name)`, or its error.
    fn get_function(&self, symbol_name: &str) -> Result<NonNull<c_void>, NativeVec<u8>> {
        let mut error = NativeVec::<u8>::new();
        let target = (&raw mut error).cast();
        let name = ByteSpan::of(symbol_name.as_bytes());
        let function = (self.services.get_function)(self.handle.as_ptr(), name, target);
        NonNull::new(function).ok_or(error)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        (self.services.close_library)(self.handle.as_ptr());
    }
}

/// `InternalSocialIntegrationPlugin`: container to track information per plugin.
struct InternalPlugin {
    /// Information supplied by plugin.
    plugin_info: PluginInfo,
    /// API supplied by plugin.
    plugin_api: PluginApi,
    /// Information supplied by `OpenTTD`.
    openttd_info: OpenTTDInfo,
    /// Library handle.
    library: Option<Library>,
    /// Information of the plugin to be used by other parts of our codebase.
    external: SocialIntegrationPlugin,
}

/// `_plugins`: list of loaded plugins. Each is a box of its own, which [`shutdown`] frees.
static PLUGINS: GameState<Vec<NonNull<InternalPlugin>>> = GameState::new(Vec::new());
/// `_loaded_social_platform`: list of Social Platform plugins already loaded. Used to prevent
/// loading a plugin for the same Social Platform twice.
static LOADED_SOCIAL_PLATFORM: GameState<BTreeSet<Vec<u8>>> = GameState::new(BTreeSet::new());

/// The plugins, each read from the list when the loop reaches it.
#[expect(unsafe_code, reason = "one copy of the static's element per step")]
fn plugins() -> impl Iterator<Item = *mut InternalPlugin> {
    (0..).map_while(|index| {
        // SAFETY: The module's contract; the borrow ends with the copy.
        unsafe { (&*PLUGINS.get()).get(index).map(|plugin| plugin.as_ptr()) }
    })
}

/// `SocialIntegration::GetPlugins`: the list of loaded social integration plugins.
#[expect(unsafe_code, reason = "the address of a live plugin's member")]
pub(crate) fn get_plugins() -> impl Iterator<Item = *mut SocialIntegrationPlugin> {
    // SAFETY: The module's contract: each plugin of the list is live.
    plugins().map(|plugin| unsafe { &raw mut (*plugin).external })
}

/// `_loaded_social_platform`, for one call.
#[expect(unsafe_code, reason = "a borrow of the static")]
fn with_loaded_platforms<R>(body: impl FnOnce(&mut BTreeSet<Vec<u8>>) -> R) -> R {
    // SAFETY: The module's contract, and no `body` here calls out.
    body(unsafe { &mut *LOADED_SOCIAL_PLATFORM.get() })
}

/// A copy of a string of a loaded plugin, which like the original's conversions to a
/// `std::string` is not checked for null.
#[expect(unsafe_code, reason = "reads a string that the plugin owns")]
fn plugin_string(string: *const c_char) -> Vec<u8> {
    // SAFETY: The module's contract: the string is live and nul-terminated.
    unsafe { CStr::from_ptr(string) }.to_bytes().to_vec()
}

/// `plugin->external.state = state`.
#[expect(unsafe_code, reason = "a store to a live plugin")]
fn set_state(plugin: *mut InternalPlugin, state: State) {
    write_field!(plugin, external.state, state);
}

/// The extension of a plugin's file name.
const EXTENSION: &str = if cfg!(windows) {
    "-social.dll"
} else if cfg!(target_vendor = "apple") {
    "-social.dylib"
} else {
    "-social.so"
};

/// `SocialIntegrationFileScanner`: helper for scanning for files with `SocialIntegration` as
/// extension.
struct SocialIntegrationFileScanner {
    services: &'static Services,
    /// Whether the build defines `ALLOW_INVALID_SIGNATURE`.
    allow_invalid_signature: bool,
}

impl InternalPlugin {
    /// The constructor, and the library's error: without one and without a library, validation
    /// failed.
    fn new(
        scanner: &SocialIntegrationFileScanner,
        filename: &[u8],
        basepath: &[u8],
    ) -> (Self, Option<NativeVec<u8>>) {
        let mut plugin = Self {
            plugin_info: PluginInfo {
                social_platform: std::ptr::null(),
                name: std::ptr::null(),
                version: std::ptr::null(),
            },
            plugin_api: PluginApi::default(),
            openttd_info: OpenTTDInfo {
                // The text of a C++ string, whose terminator follows it.
                openttd_version: crate::rev::revision(scanner.services.shared)
                    .revision
                    .data
                    .cast(),
            },
            library: None,
            external: SocialIntegrationPlugin {
                basepath: NativeVec::from_vec(basepath.to_vec()),
                social_platform: NativeVec::from_vec(b"unknown".to_vec()),
                name: NativeVec::new(),
                version: NativeVec::new(),
                state: State::FAILED,
            },
        };

        let signature = [filename, b".sig"].concat();
        if !validate_signature_file(&signature, scanner.allow_invalid_signature) {
            plugin.external.state = State::INVALID_SIGNATURE;
            return (plugin, None);
        }

        match Library::open(scanner.services, filename) {
            Ok(library) => {
                plugin.library = Some(library);
                (plugin, None)
            }
            Err(error) => (plugin, Some(error)),
        }
    }
}

/// The function `symbol_name` of the plugin's library; where it is missing, the plugin's API is
/// not supported.
#[expect(unsafe_code, reason = "a borrow of the live plugin's library")]
fn find_function(
    plugin: *mut InternalPlugin,
    basepath: &[u8],
    symbol_name: &str,
    message_name: &str,
) -> Option<NonNull<c_void>> {
    // SAFETY: The module's contract; the borrow ends with the statement, whose call of the
    // loader reaches no plugin's record.
    let function = unsafe { (*plugin).library.as_ref() }?.get_function(symbol_name);
    match function {
        Ok(function) => Some(function),
        Err(error) => {
            set_state(plugin, State::UNSUPPORTED_API);

            debug!(
                misc,
                0,
                "[Social Integration: {}] Failed to find symbol {}: {}",
                Bytes(basepath),
                message_name,
                Bytes(&error)
            );
            None
        }
    }
}

/// `SocialIntegrationFileScanner::AddFile` from the lookup of the plugin's functions: whether
/// the plugin runs.
#[expect(
    unsafe_code,
    reason = "calls the plugin's functions, which its library holds, over its live record"
)]
fn start_plugin(plugin: *mut InternalPlugin, basepath: &[u8]) -> bool {
    let name = "SocialIntegration_v1_GetInfo";
    let Some(getinfo_func) = find_function(plugin, basepath, name, "SocialPlugin_v1_GetInfo")
    else {
        return false;
    };
    let name = "SocialIntegration_v1_Init";
    let Some(init_func) = find_function(plugin, basepath, name, "SocialPlugin_v1_Init") else {
        return false;
    };
    // SAFETY: The interface's contract: the library's symbols of these names have these types.
    let (getinfo_func, init_func) = unsafe {
        (
            std::mem::transmute::<NonNull<c_void>, GetInfo>(getinfo_func),
            std::mem::transmute::<NonNull<c_void>, Init>(init_func),
        )
    };

    // SAFETY: The module's contract; the plugin fills its live record.
    unsafe { getinfo_func(&raw mut (*plugin).plugin_info) };
    let plugin_info = read_field!(plugin, plugin_info);
    /* Setup the information for the outside world to see. */
    {
        // SAFETY: The module's contract; the borrow ends with the block.
        let external = unsafe { &mut (*plugin).external };
        external.social_platform = NativeVec::from_vec(plugin_string(plugin_info.social_platform));
        external.name = NativeVec::from_vec(plugin_string(plugin_info.name));
        external.version = NativeVec::from_vec(plugin_string(plugin_info.version));
    }

    /* Lowercase the string for comparison. */
    let mut lc_social_platform = plugin_string(plugin_info.social_platform);
    strtolower(&mut lc_social_platform, 0);

    /* Prevent more than one plugin for a certain Social Platform to be loaded, as that never ends well. */
    if !with_loaded_platforms(|platforms| platforms.insert(lc_social_platform)) {
        set_state(plugin, State::DUPLICATE);

        debug!(
            misc,
            0,
            "[Social Integration: {}] Another plugin for {} is already loaded",
            Bytes(basepath),
            Bytes(&plugin_string(plugin_info.social_platform))
        );
        return false;
    }

    // SAFETY: The module's contract: the plugin's record stays where it is until its shutdown.
    let state = unsafe {
        init_func(
            &raw mut (*plugin).plugin_api,
            &raw const (*plugin).openttd_info,
        )
    };
    let plugin_info = read_field!(plugin, plugin_info);
    match state {
        InitResult::SUCCESS => {
            set_state(plugin, State::RUNNING);

            debug!(
                misc,
                1,
                "[Social Integration: {}] Loaded for {}: {} ({})",
                Bytes(basepath),
                Bytes(&plugin_string(plugin_info.social_platform)),
                Bytes(&plugin_string(plugin_info.name)),
                Bytes(&plugin_string(plugin_info.version))
            );
            true
        }

        InitResult::FAILED => {
            set_state(plugin, State::FAILED);

            debug!(
                misc,
                0,
                "[Social Integration: {}] Failed to initialize",
                Bytes(basepath)
            );
            false
        }

        InitResult::PLATFORM_NOT_RUNNING => {
            set_state(plugin, State::PLATFORM_NOT_RUNNING);

            debug!(
                misc,
                1,
                "[Social Integration: {}] Failed to initialize: {} is not running",
                Bytes(basepath),
                Bytes(&plugin_string(plugin_info.social_platform))
            );
            false
        }

        _ => not_reached(),
    }
}

impl FileScanner for SocialIntegrationFileScanner {
    #[expect(unsafe_code, reason = "a push to the static's list")]
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        let basepath = &filename[basepath_length..];
        debug!(
            misc,
            1,
            "[Social Integration: {}] Loading ...",
            Bytes(basepath)
        );

        let (plugin, error) = InternalPlugin::new(self, filename, basepath);
        let loaded = plugin.library.is_some();
        let plugin = NonNull::from(Box::leak(Box::new(plugin)));
        // SAFETY: The module's contract; the borrow ends with the push.
        unsafe { (&mut *PLUGINS.get()).push(plugin) };

        if let Some(error) = error {
            set_state(plugin.as_ptr(), State::FAILED);

            debug!(
                misc,
                0,
                "[Social Integration: {}] Failed to load library: {}",
                Bytes(basepath),
                Bytes(&error)
            );
        }
        /* Validation failed, so no library was loaded. */
        ControlFlow::Continue(loaded && start_plugin(plugin.as_ptr(), basepath))
    }
}

/// `SocialIntegration::Initialize`: initialize the social integration system, loading any social
/// integration plugins that are available.
fn initialize(services: &'static Services, allow_invalid_signature: bool) {
    let mut scanner = SocialIntegrationFileScanner {
        services,
        allow_invalid_signature,
    };
    let mut scan = Scan {
        scanner: &mut scanner,
        extension: EXTENSION.as_bytes(),
    };
    if let Err(end) = scan.scan(Subdirectory::SOCIAL_INTEGRATION_DIR, false, true) {
        end.terminate();
    }
}

/// `PluginCall`: call the function pointer `func` of a plugin, unless it is null or the plugin
/// is not running.
#[expect(unsafe_code, reason = "calls the plugin's function")]
fn plugin_call(plugin: *mut InternalPlugin, func: fn(&PluginApi) -> Option<Event>) {
    if read_field!(plugin, external.state) != State::RUNNING {
        return;
    }

    if let Some(func) = func(&read_field!(plugin, plugin_api)) {
        // SAFETY: The module's contract: the running plugin's library is loaded.
        unsafe { func() };
    }
}

/// [`plugin_call`] of a function that takes the width and the height of the map, of every
/// plugin.
#[expect(unsafe_code, reason = "calls the plugins' functions")]
fn event_enter_map(shared: &Shared, func: fn(&PluginApi) -> Option<MapEvent>) {
    let world = World::new(shared);
    let (map_width, map_height) = (world.dimensions.size_x(), world.size_y());
    for plugin in plugins() {
        if read_field!(plugin, external.state) != State::RUNNING {
            continue;
        }

        if let Some(func) = func(&read_field!(plugin, plugin_api)) {
            // SAFETY: The module's contract: the running plugin's library is loaded.
            unsafe { func(map_width, map_height) };
        }
    }
}

/// `SocialIntegration::Shutdown`: shutdown the social integration system, and all social
/// integration plugins that are loaded.
#[expect(unsafe_code, reason = "takes the static's list and frees its plugins")]
fn shutdown() {
    for plugin in plugins() {
        plugin_call(plugin, |api| api.shutdown);
    }

    // SAFETY: The module's contract; the borrow ends with the statement.
    let plugins = std::mem::take(unsafe { &mut *PLUGINS.get() });
    for plugin in plugins {
        // SAFETY: The scan took the plugin from a box, and the list no longer holds it.
        drop(unsafe { Box::from_raw(plugin.as_ptr()) });
    }
    with_loaded_platforms(BTreeSet::clear);
}

/// `SocialIntegration::RunCallbacks`: allow any social integration library to handle their own
/// events.
#[expect(
    unsafe_code,
    reason = "calls the plugin's function and reads its string"
)]
pub(crate) fn run_callbacks() {
    for plugin in plugins() {
        if read_field!(plugin, external.state) != State::RUNNING {
            continue;
        }

        if let Some(run_callbacks) = read_field!(plugin, plugin_api.run_callbacks) {
            // SAFETY: The module's contract: the running plugin's library is loaded.
            if unsafe { run_callbacks() } == 0 {
                // SAFETY: The module's contract; the borrow ends with the message.
                let basepath = unsafe { &(*plugin).external.basepath };
                debug!(
                    misc,
                    1,
                    "[Social Plugin: {}] Requested to be unloaded",
                    Bytes(basepath)
                );

                // The set holds lower-case names, and so keeps any other.
                let platform = plugin_string(read_field!(plugin, plugin_info.social_platform));
                with_loaded_platforms(|platforms| platforms.remove(&platform));
                set_state(plugin, State::UNLOADED);
                // As in the original this calls nothing: the plugin is no longer running.
                plugin_call(plugin, |api| api.shutdown);
            }
        }
    }
}

/// `SocialIntegration::EventEnterMainMenu`: user entered the main menu.
fn event_enter_main_menu() {
    for plugin in plugins() {
        plugin_call(plugin, |api| api.event_enter_main_menu);
    }
}

/// `SocialIntegration::EventEnterMultiplayer(Map::SizeX(), Map::SizeY())`: user entered a
/// multiplayer game.
pub(crate) fn event_enter_multiplayer(shared: &Shared) {
    event_enter_map(shared, |api| api.event_enter_multiplayer);
}

/// `SocialIntegration::EventJoiningMultiplayer`: user is joining a multiplayer game.
pub(crate) fn event_joining_multiplayer() {
    for plugin in plugins() {
        plugin_call(plugin, |api| api.event_joining_multiplayer);
    }
}

/// `UpdateSocialIntegration` (`openttd.cpp`). `networking` is `_networking`.
pub(crate) fn update_social_integration(
    shared: &Shared,
    networking: extern "C" fn() -> bool,
    game_mode: GameMode,
) {
    match game_mode {
        GameMode::GM_BOOTSTRAP | GameMode::GM_MENU => event_enter_main_menu(),

        GameMode::GM_NORMAL => {
            if networking() {
                event_enter_multiplayer(shared);
            } else {
                event_enter_map(shared, |api| api.event_enter_singleplayer);
            }
        }

        GameMode::GM_EDITOR => event_enter_map(shared, |api| api.event_enter_scenario_editor),

        _ => {}
    }
}

/// `SocialIntegration::Initialize`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_social_integration_initialize(
    services: &'static Services,
    allow_invalid_signature: bool,
) {
    initialize(services, allow_invalid_signature);
}

/// The plugin at an index of `SocialIntegration::GetPlugins()`, or null past the last one. It
/// lives until [`openttd_rust_social_integration_shutdown`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_social_integration_plugin(
    index: usize,
) -> *mut SocialIntegrationPlugin {
    get_plugins().nth(index).unwrap_or(std::ptr::null_mut())
}

/// `SocialIntegration::Shutdown`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_social_integration_shutdown() {
    shutdown();
}

#[cfg(test)]
mod tests;
