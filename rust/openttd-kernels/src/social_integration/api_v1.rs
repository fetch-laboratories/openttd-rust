//! Version 1 definition of the `OpenTTD` Social Integration Plugin API
//! (`openttd_social_integration_api_v1.h`).
//!
//! Copyright 2024 `OpenTTD` project
//!
//! Permission is hereby granted, free of charge, to any person obtaining
//! a copy of this software and associated documentation files
//! (the "Software"), to deal in the Software without restriction,
//! including without limitation the rights to use, copy, modify, merge,
//! publish, distribute, sublicense, and/or sell copies of the Software,
//! and to permit persons to whom the Software is furnished to do so,
//! subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included
//! in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
//! THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR
//! OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
//! ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
//! OTHER DEALINGS IN THE SOFTWARE.
//!
//! Although all the source-files created by `OpenTTD` are licensed under the GPL-v2, this file is
//! an exception. This file is part of the API for social integration plugins, and licensed under
//! the MIT license, to allow for non-free implementations.
//!
//! A plugin is built against the C header, so the records have its layout. Its functions return,
//! and do not unwind.

use std::ffi::{c_char, c_int, c_uint};

/// `OpenTTD_SocialIntegration_v1_PluginInfo`: pointers supplied by the plugin for `OpenTTD` to
/// use. Each is UTF-8 and nul-terminated; the plugin is and remains the owner of the memory.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct PluginInfo {
    /// The Social Platform this plugin is for.
    ///
    /// As there can only be one plugin active for each Social Platform, this value is used to
    /// determine which plugin to use.
    ///
    /// A complete list of names can be found here:
    /// <https://wiki.openttd.org/en/Development/Social%20Integration>
    ///
    /// Please use names from that list, including capitalization.
    ///
    /// If you create a plugin for a new Social Platform, please add it to the wiki page.
    pub(super) social_platform: *const c_char,
    /// Full name of the plugin.
    pub(super) name: *const c_char,
    /// Version of the plugin.
    pub(super) version: *const c_char,
}

/// A function of the plugin that takes nothing.
pub(super) type Event = unsafe extern "C" fn();
/// A function of the plugin that takes the width and the height of the map in tiles.
pub(super) type MapEvent = unsafe extern "C" fn(map_width: c_uint, map_height: c_uint);

/// `OpenTTD_SocialIntegration_v1_PluginApi`: pointers supplied by the plugin for `OpenTTD` to
/// use. One is null if the plugin does not support a feature.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PluginApi {
    /// `OpenTTD` tells the plugin to shut down.
    ///
    /// The plugin should free any resources it allocated, and must not call any of the callback
    /// functions after this call.
    pub(super) shutdown: Option<Event>,
    /// `OpenTTD` calls this function at regular intervals, to handle any callbacks the plugin
    /// might have.
    ///
    /// Returns true if the plugin wants to be called again, false if the plugin wants to be
    /// unloaded: a C++ `bool`, of which Rust reads the byte.
    pub(super) run_callbacks: Option<unsafe extern "C" fn() -> u8>,
    /// The player has entered the main menu.
    pub(super) event_enter_main_menu: Option<Event>,
    /// The player has entered the Scenario Editor.
    pub(super) event_enter_scenario_editor: Option<MapEvent>,
    /// The player has entered a singleplayer game.
    pub(super) event_enter_singleplayer: Option<MapEvent>,
    /// The player has entered a multiplayer game.
    pub(super) event_enter_multiplayer: Option<MapEvent>,
    /// The player is joining a multiplayer game.
    ///
    /// This is followed by `event_enter_multiplayer` if the join was successful.
    pub(super) event_joining_multiplayer: Option<Event>,
}

/// `OpenTTD_SocialIntegration_v1_OpenTTDInfo`: pointers supplied by `OpenTTD`, for the plugin to
/// use.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct OpenTTDInfo {
    /// Version of `OpenTTD`. UTF-8, nul-terminated. `OpenTTD` is and remains the owner of the
    /// memory.
    pub(super) openttd_version: *const c_char,
}

/// `OpenTTD_SocialIntegration_v1_InitResult`: the result of the initialization.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct InitResult(pub(super) c_int);
impl InitResult {
    /// Plugin initialized successfully.
    pub(super) const SUCCESS: Self = Self(1);
    /// Plugin failed to initialize (generic error).
    pub(super) const FAILED: Self = Self(-1);
    /// The Social Platform is not running.
    pub(super) const PLATFORM_NOT_RUNNING: Self = Self(-2);
}

/// `OpenTTD_SocialIntegration_v1_Init`: type of the Init function the plugin is expected to
/// export from its dynamic library.
///
/// The plugin has to export the implementation of this function as `SocialIntegration_vN_Init`,
/// where N is the API version this entry point is for. A single plugin can have multiple
/// versions implemented.
///
/// `plugin_api` is the structure the plugin must fill with pointers. `openttd_info` is the
/// structure that `OpenTTD` filled with pointers. All pointers will remain valid until
/// `shutdown`.
pub(super) type Init = unsafe extern "C" fn(
    plugin_api: *mut PluginApi,
    openttd_info: *const OpenTTDInfo,
) -> InitResult;

/// `OpenTTD_SocialIntegration_v1_GetInfo`: type of the `GetInfo` function the plugin is expected
/// to export from its dynamic library, as `SocialIntegration_vN_GetInfo`. `plugin_info` is the
/// structure the plugin must fill with pointers.
pub(super) type GetInfo = unsafe extern "C" fn(plugin_info: *mut PluginInfo);
