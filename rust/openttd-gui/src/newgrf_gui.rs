/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to change `NewGRF` settings (`newgrf_gui.cpp`): the settings window, its custom layout
//! widget, the parameter window, the save preset window, the scan progress window, the textfile
//! window, and the shared info/error/missing-content helpers.
//!
//! # Safety contract
//!
//! Every entry runs on the main/game thread under the game-state mutex, as the original's GUI does.
//! A [`GrfConfigRef`] holds a non-null address of a `GRFConfig` owned by `_all_grfs`, `_grfconfig`,
//! `_grfconfig_newgame`, a server's list, or `NewGRFWindow::actives`. An available config pointer is
//! read only while no rebuild of `avails` is due (or after `build_availables` has found it), and a
//! `NewGRFTextfile`'s config stays live until its parent `NewGRFWindow` closes it before freeing or
//! replacing the config (see [`settings`] module docs). No borrow of a `GRFConfig` or
//! `GRFConfigList` spans a call that mutates it or enters a window.

pub(crate) mod display;
pub(crate) mod parameters;
pub(crate) mod preset;
pub(crate) mod scan;
pub(crate) mod settings;

use crate::error_gui::show_error_message;
use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    ContentInfo, ContentInfoState, ContentType, ErrorMessageData, GRFConfig, GRFConfigFlag,
    GRFConfigList, GRFPalette, GRFStatus, NativeVec, Point, Rect, Subdirectory, TextStyle,
    TextfileType, WarningLevel, WindowRef, current_grf_configs, draw_string_multi_line,
    format_md5sum, game_mode, get_encoded_string, get_string, grf_build_param_list,
    settings_client, show_network_content_list_window, terminate_thrown, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::strings_type::{EncodedString, StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_CONTENT_TYPE_NEWGRF, STR_JUST_RAW_STRING, STR_NEWGRF_COMPATIBLE_LOADED,
    STR_NEWGRF_ERROR_FATAL_POPUP, STR_NEWGRF_ERROR_MSG_ERROR, STR_NEWGRF_ERROR_MSG_FATAL,
    STR_NEWGRF_ERROR_POPUP, STR_NEWGRF_SETTINGS_DISABLED, STR_NEWGRF_SETTINGS_FILENAME,
    STR_NEWGRF_SETTINGS_GRF_ID, STR_NEWGRF_SETTINGS_INCOMPATIBLE, STR_NEWGRF_SETTINGS_MD5SUM,
    STR_NEWGRF_SETTINGS_MIN_VERSION, STR_NEWGRF_SETTINGS_NO_INFO, STR_NEWGRF_SETTINGS_NOT_FOUND,
    STR_NEWGRF_SETTINGS_PALETTE, STR_NEWGRF_SETTINGS_PALETTE_DEFAULT,
    STR_NEWGRF_SETTINGS_PALETTE_DEFAULT_32BPP, STR_NEWGRF_SETTINGS_PALETTE_LEGACY,
    STR_NEWGRF_SETTINGS_PALETTE_LEGACY_32BPP, STR_NEWGRF_SETTINGS_PARAMETER,
    STR_NEWGRF_SETTINGS_PARAMETER_NONE, STR_NEWGRF_SETTINGS_VERSION, STR_NULL,
};
use std::ptr::NonNull;

/// Non-null address of a `GRFConfig`. A configuration has no ID (its GRF ID and checksum can stand
/// twice among active configs, and selection follows the item, not the place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrfConfigRef(NonNull<GRFConfig>);

impl GrfConfigRef {
    /// Wrap a pointer if non-null.
    pub(crate) const fn new(ptr: *mut GRFConfig) -> Option<Self> {
        match NonNull::new(ptr) {
            Some(nn) => Some(Self(nn)),
            None => None,
        }
    }

    /// The raw mutable pointer.
    pub(crate) const fn as_ptr(self) -> *mut GRFConfig {
        self.0.as_ptr()
    }

    /// The raw const pointer.
    pub(crate) const fn as_const(self) -> *const GRFConfig {
        self.0.as_ptr().cast_const()
    }

    /// Borrow the live config for a single read or closure that enters no window and mutates no
    /// config list.
    #[expect(unsafe_code, reason = "borrows a live config (the module's contract)")]
    pub(crate) fn with<R>(self, f: impl FnOnce(&GRFConfig) -> R) -> R {
        // SAFETY: The module's contract: the config is live and `f` does not mutate or free it.
        f(unsafe { self.0.as_ref() })
    }

    /// Mutably borrow the live config for a single write that enters no window.
    #[expect(
        unsafe_code,
        reason = "mutably borrows a live config (the module's contract)"
    )]
    pub(crate) fn with_mut<R>(self, f: impl FnOnce(&mut GRFConfig) -> R) -> R {
        // SAFETY: The module's contract: the config is live and unaliased for the duration of `f`.
        f(unsafe { &mut *self.0.as_ptr() })
    }
}

/// Borrow the name bytes of a live `GRFConfig` while the config is not mutated.
#[expect(unsafe_code, reason = "borrows a live config's name")]
pub(crate) fn config_name(c: &GRFConfig) -> &[u8] {
    // SAFETY: The module's contract: the name does not change while borrowed.
    unsafe { c.get_name().bytes() }
}

/// Borrow the description bytes of a live `GRFConfig` while the config is not mutated.
#[expect(unsafe_code, reason = "borrows a live config's description")]
pub(crate) fn config_description(c: &GRFConfig) -> Option<&[u8]> {
    // SAFETY: The module's contract: the description does not change while borrowed.
    c.get_description().map(|span| unsafe { span.bytes() })
}

/// Borrow the URL bytes of a live `GRFConfig` while the config is not mutated.
#[expect(unsafe_code, reason = "borrows a live config's URL")]
pub(crate) fn config_url(c: &GRFConfig) -> Option<&[u8]> {
    // SAFETY: The module's contract: the URL does not change while borrowed.
    c.get_url().map(|span| unsafe { span.bytes() })
}

/// Default multiline text style (`TC_FROMSTRING`, `SA_TOP | SA_LEFT`, `FS_NORMAL`).
const fn multiline_style(colour: TextColour) -> TextStyle {
    TextStyle {
        colour,
        align: StringAlignment::SA_TOP.with(StringAlignment::SA_LEFT),
        underline: false,
        fontsize: FontSize::FS_NORMAL,
    }
}

/// `ShowNewGRFError`: show the first `NewGRF` error we can find.
#[expect(unsafe_code, reason = "reads the live global _grfconfig list")]
pub(crate) fn show_newgrf_error() {
    // Do not show errors when entering the main screen
    if game_mode() == GameMode::GM_MENU {
        return;
    }

    for ptr in current_grf_configs() {
        let found = {
            // SAFETY: The module's contract: `_grfconfig` elements are live, and the borrow ends
            // before `show_error_message`.
            let c = unsafe { &*ptr };
            // Only show Fatal and Error level messages
            let Some(error) = c.errors.last() else {
                continue;
            };
            if error.severity != STR_NEWGRF_ERROR_MSG_FATAL
                && error.severity != STR_NEWGRF_ERROR_MSG_ERROR
            {
                continue;
            }

            let message_id = if error.message == STR_NULL {
                STR_JUST_RAW_STRING
            } else {
                error.message
            };
            let params = [
                StringParameterData::String(config_name(c)),
                StringParameterData::Integer(u64::from(message_id.base())),
                StringParameterData::String(&error.custom_message),
                StringParameterData::String(&c.filename),
                StringParameterData::String(&error.data),
                StringParameterData::Integer(u64::from(error.param_value[0])),
                StringParameterData::Integer(u64::from(error.param_value[1])),
            ];

            if error.severity == STR_NEWGRF_ERROR_MSG_FATAL {
                (
                    WarningLevel::WL_CRITICAL,
                    get_encoded_string(STR_NEWGRF_ERROR_FATAL_POPUP, &params),
                )
            } else {
                (
                    WarningLevel::WL_ERROR,
                    get_encoded_string(STR_NEWGRF_ERROR_POPUP, &params),
                )
            }
        };

        let (wl, summary_msg) = found;
        show_error_message(
            wl,
            ErrorMessageData {
                is_critical: wl == WarningLevel::WL_CRITICAL,
                summary_msg,
                detailed_msg: EncodedString::default(),
                extra_msg: EncodedString::default(),
                position: Point { x: 0, y: 0 },
                company: CompanyID::Invalid,
            },
        );
        break;
    }
}

/// `GetGRFPaletteString`.
fn get_grf_palette_string(c: &GRFConfig) -> StringID {
    if (c.palette & GRFPalette::GRFP_BLT_32BPP.to_underlying()) != 0 {
        if (c.palette & GRFPalette::GRFP_USE_WINDOWS.to_underlying()) != 0 {
            STR_NEWGRF_SETTINGS_PALETTE_LEGACY_32BPP
        } else {
            STR_NEWGRF_SETTINGS_PALETTE_DEFAULT_32BPP
        }
    } else if (c.palette & GRFPalette::GRFP_USE_WINDOWS.to_underlying()) != 0 {
        STR_NEWGRF_SETTINGS_PALETTE_LEGACY
    } else {
        STR_NEWGRF_SETTINGS_PALETTE_DEFAULT
    }
}

/// Draw the error list, filename, GRFID, version numbers, and MD5 sum lines of `ShowNewGRFInfo`.
fn draw_newgrf_header_info(c: &GRFConfig, tr: &mut Rect, default_style: TextStyle) {
    for error in &c.errors {
        let params = [
            StringParameterData::String(&error.custom_message), // is skipped by built-in messages
            StringParameterData::String(&c.filename),
            StringParameterData::String(&error.data),
            StringParameterData::Integer(u64::from(error.param_value[0])),
            StringParameterData::Integer(u64::from(error.param_value[1])),
        ];
        let msg_id = if error.message == STR_NULL {
            STR_JUST_RAW_STRING
        } else {
            error.message
        };
        let inner = get_string(msg_id, params);
        let text = get_string(error.severity, [StringParameterData::String(&inner)]);
        tr.top = draw_string_multi_line(*tr, &text, default_style);
    }

    // Draw filename or not if it is not known (GRF sent over internet)
    if !c.filename.is_empty() {
        let text = get_string(
            STR_NEWGRF_SETTINGS_FILENAME,
            [StringParameterData::String(&c.filename)],
        );
        tr.top = draw_string_multi_line(*tr, &text, default_style);
    }

    // Prepare and draw GRF ID
    let grfid_hex = format!("{:08X}", c.ident.grfid.swap_bytes());
    let text = get_string(
        STR_NEWGRF_SETTINGS_GRF_ID,
        [StringParameterData::String(grfid_hex.as_bytes())],
    );
    tr.top = draw_string_multi_line(*tr, &text, default_style);

    let gui = &settings_client().gui;
    let show_version = gui.newgrf_developer_tools.get() || gui.newgrf_show_old_versions.get();
    if show_version && c.version != 0 {
        let text = get_string(
            STR_NEWGRF_SETTINGS_VERSION,
            [StringParameterData::Integer(u64::from(c.version))],
        );
        tr.top = draw_string_multi_line(*tr, &text, default_style);
    }
    if show_version && c.min_loadable_version != 0 {
        let text = get_string(
            STR_NEWGRF_SETTINGS_MIN_VERSION,
            [StringParameterData::Integer(u64::from(
                c.min_loadable_version,
            ))],
        );
        tr.top = draw_string_multi_line(*tr, &text, default_style);
    }

    // Prepare and draw MD5 sum
    let md5 = format_md5sum(&c.ident.md5sum);
    let text = get_string(
        STR_NEWGRF_SETTINGS_MD5SUM,
        [StringParameterData::String(&md5)],
    );
    tr.top = draw_string_multi_line(*tr, &text, default_style);
}

/// `ShowNewGRFInfo`: draw the details of a `GRFConfig` into `r`.
pub(crate) fn show_newgrf_info(c: &GRFConfig, r: Rect, show_params: bool) {
    let mut tr = r.shrink(widget_dimensions().frametext);
    let default_style = multiline_style(TextColour::TC_FROMSTRING);

    draw_newgrf_header_info(c, &mut tr, default_style);

    // Show GRF parameter list
    if show_params {
        let text = if c.param.is_empty() {
            get_string(
                STR_NEWGRF_SETTINGS_PARAMETER,
                [
                    StringParameterData::Integer(u64::from(
                        STR_NEWGRF_SETTINGS_PARAMETER_NONE.base(),
                    )),
                    StringParameterData::Empty,
                ],
            )
        } else {
            let param_list = grf_build_param_list(c);
            get_string(
                STR_NEWGRF_SETTINGS_PARAMETER,
                [
                    StringParameterData::Integer(u64::from(STR_JUST_RAW_STRING.base())),
                    StringParameterData::String(param_list.as_bytes()),
                ],
            )
        };
        tr.top = draw_string_multi_line(tr, &text, default_style);

        // Draw the palette of the NewGRF
        let text = get_string(
            STR_NEWGRF_SETTINGS_PALETTE,
            [StringParameterData::Integer(u64::from(
                get_grf_palette_string(c).base(),
            ))],
        );
        tr.top = draw_string_multi_line(tr, &text, default_style);
    }

    // Show flags
    if c.status == GRFStatus::GCS_NOT_FOUND {
        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_NEWGRF_SETTINGS_NOT_FOUND, []),
            default_style,
        );
    }
    if c.status == GRFStatus::GCS_DISABLED {
        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_NEWGRF_SETTINGS_DISABLED, []),
            default_style,
        );
    }
    if c.flags.test(GRFConfigFlag::Invalid) {
        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_NEWGRF_SETTINGS_INCOMPATIBLE, []),
            default_style,
        );
    }
    if c.flags.test(GRFConfigFlag::Compatible) {
        tr.top = draw_string_multi_line(
            tr,
            &get_string(STR_NEWGRF_COMPATIBLE_LOADED, []),
            default_style,
        );
    }

    // Draw GRF info if it exists
    if let Some(desc) = config_description(c)
        && !desc.is_empty()
    {
        let text = get_string(STR_JUST_RAW_STRING, [StringParameterData::String(desc)]);
        let _ = draw_string_multi_line(tr, &text, multiline_style(TextColour::TC_BLACK));
    } else {
        let _ = draw_string_multi_line(
            tr,
            &get_string(STR_NEWGRF_SETTINGS_NO_INFO, []),
            default_style,
        );
    }
}

/// `ShowMissingContentWindow`: show the content list window with all missing grfs from the given
/// list.
#[expect(unsafe_code, reason = "reads the configs of a live GRFConfigList")]
pub(crate) fn show_missing_content_window(list: *const GRFConfigList) {
    // Only show the things in the current list, or everything when nothing's selected
    let mut cv = Vec::new();
    // SAFETY: The module's contract: `list` is live, and the snapshot of pointers ends before
    // `show_network_content_list_window`.
    let configs = unsafe { (*list).to_vec() };
    for ptr in configs {
        // SAFETY: The module's contract: every element of `list` is live.
        let c = unsafe { &*ptr };
        if c.status != GRFStatus::GCS_NOT_FOUND && !c.flags.test(GRFConfigFlag::Compatible) {
            continue;
        }

        let mut ci = Box::new(ContentInfo {
            r#type: ContentType::CONTENT_TYPE_NEWGRF.to_underlying(),
            name: NativeVec::from_vec(config_name(c).to_vec()),
            unique_id: c.ident.grfid.swap_bytes(),
            md5sum: if c.flags.test(GRFConfigFlag::Compatible) {
                c.original_md5sum
            } else {
                c.ident.md5sum
            },
            ..ContentInfo::default()
        });
        ci.set_state(ContentInfoState::DoesNotExist);
        cv.push(ci);
    }
    show_network_content_list_window(
        cv,
        ContentType::CONTENT_TYPE_NEWGRF,
        ContentType::CONTENT_TYPE_END,
    );
}

/// [`show_missing_content_window`] for C++ callers (`fios_gui.cpp`, #1517).
///
/// # Safety
/// `list` names a live `GRFConfigList`.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live list")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_missing_content_window(list: *const GRFConfigList) {
    show_missing_content_window(list);
}

/// `NewGRFTextfileWindow`: window for displaying the textfile of a `NewGRF`.
#[derive(Debug)]
pub(crate) struct NewGRFTextfile {
    /// View the textfile of this `GRFConfig`. The window that has the config is the parent, which
    /// closes this one before it frees the config.
    grf_config: *const GRFConfig,
}

impl NewGRFTextfile {
    /// Raw address of the source `GRFConfig` (for identity comparisons without dereferencing).
    pub(crate) const fn grf_config(&self) -> *const GRFConfig {
        self.grf_config
    }

    #[expect(unsafe_code, reason = "borrows the live config")]
    fn config(&self) -> &GRFConfig {
        // SAFETY: As the member says.
        unsafe { &*self.grf_config }
    }
}

impl TextfileSource for NewGRFTextfile {
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let content_type = StringParameterData::Integer(STR_CONTENT_TYPE_NEWGRF.base().into());
        let name = StringParameterData::String(config_name(self.config()));
        get_string(stringid, [content_type, name])
    }
}

/// `ShowNewGRFTextfileWindow`: open the window of the textfile of a `NewGRF`. The config `c` stays
/// until `parent` closes the window.
pub(crate) fn show_newgrf_textfile_window(
    parent: WindowRef,
    file_type: TextfileType,
    c: *const GRFConfig,
) {
    close_textfile_of(parent, file_type);
    let source = NewGRFTextfile { grf_config: c };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        let Some(textfile) = this.source().config().get_textfile(file_type) else {
            terminate_thrown("std::bad_optional_access", "bad optional access");
        };
        this.load_textfile(w, &textfile, Subdirectory::NEWGRF_DIR);
    });
}
