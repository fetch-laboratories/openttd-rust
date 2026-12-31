/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to access manuals and related (`help_gui.cpp`).

use crate::textfile_gui::{TextfileSource, TextfileWindow};
use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    NWidgetPart, Point, RustWindowDesc, Searchpath, Subdirectory, TextfileType, WidgetDimensions,
    WidgetID, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, allocate_window_desc_front, fio_check_file_exists,
    fio_get_directory, get_string, new_window, open_browser,
};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_HELP_WINDOW_BUGTRACKER, STR_HELP_WINDOW_CAPTION, STR_HELP_WINDOW_CHANGELOG,
    STR_HELP_WINDOW_COMMUNITY, STR_HELP_WINDOW_DOCUMENTS, STR_HELP_WINDOW_FONTS,
    STR_HELP_WINDOW_KNOWN_BUGS, STR_HELP_WINDOW_LICENSE, STR_HELP_WINDOW_MAIN_WEBSITE,
    STR_HELP_WINDOW_MANUAL_WIKI, STR_HELP_WINDOW_README, STR_HELP_WINDOW_WEBSITES, STR_NULL,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding_rect,
    set_pip, set_string_tip,
};
use openttd_kernels::widgets::{
    WID_HW_BUGTRACKER, WID_HW_CHANGELOG, WID_HW_COMMUNITY, WID_HW_FONTS, WID_HW_KNOWN_BUGS,
    WID_HW_LICENSE, WID_HW_README, WID_HW_WEBSITE, WID_HW_WIKI, WID_TF_WRAPTEXT,
};

const README_FILENAME: &[u8] = b"README.md";
const CHANGELOG_FILENAME: &[u8] = b"changelog.md";
const KNOWN_BUGS_FILENAME: &[u8] = b"known-bugs.md";
const LICENSE_FILENAME: &[u8] = b"COPYING.md";
const FONTS_FILENAME: &[u8] = b"fonts.md";

const WEBSITE_LINK: &[u8] = b"https://www.openttd.org/";
const WIKI_LINK: &[u8] = b"https://wiki.openttd.org/";
const BUGTRACKER_LINK: &[u8] = b"https://bugs.openttd.org/";
const COMMUNITY_LINK: &[u8] = b"https://community.openttd.org/";

/// Only show the first 20 changelog versions in the textfile viewer.
const CHANGELOG_VERSIONS_LIMIT: usize = 20;

/// `FindGameManualFilePath`: find the path to the game manual file. Returns the path to the
/// filename if found.
fn find_game_manual_file_path(filename: &[u8], subdir: Subdirectory) -> Option<Vec<u8>> {
    const SEARCHPATHS: [Searchpath; 5] = [
        Searchpath::SP_APPLICATION_BUNDLE_DIR,
        Searchpath::SP_INSTALLATION_DIR,
        Searchpath::SP_SHARED_DIR,
        Searchpath::SP_BINARY_DIR,
        Searchpath::SP_WORKING_DIR,
    ];

    SEARCHPATHS.into_iter().find_map(|sp| {
        let mut file_path = fio_get_directory(sp, subdir);
        file_path.extend_from_slice(filename);
        fio_check_file_exists(&file_path, Subdirectory::NO_DIRECTORY).then_some(file_path)
    })
}

/// `GameManualTextfileWindow`: window class displaying the game manual textfile viewer.
#[derive(Debug)]
struct GameManual;

impl GameManual {
    /// The constructor.
    fn open(filename: &[u8], subdir: Subdirectory) {
        TextfileWindow::open(None, TextfileType::TFT_GAME_MANUAL, Self, |this, w| {
            // Mark the content of these files as trusted.
            this.trusted.set(true);

            // The user could, in theory, have moved the file. So just show an empty window if that
            // is the case.
            let Some(filepath) = find_game_manual_file_path(filename, subdir) else {
                return;
            };

            this.filepath.with_mut(|path| path.clone_from(&filepath));
            this.load_textfile(w, &filepath, Subdirectory::NO_DIRECTORY);
            this.on_click(w, Point { x: 0, y: 0 }, WID_TF_WRAPTEXT, 1);
        });
    }

    /// `AfterLoadChangelog`: for changelog files, truncate the file after
    /// [`CHANGELOG_VERSIONS_LIMIT`] versions.
    ///
    /// This is hardcoded and assumes "###" is used to separate versions.
    fn after_load_changelog(this: &TextfileWindow<Self>) {
        this.text.with_mut(|text| {
            // Look for lines beginning with ###, they indicate a release name.
            let mut versions = text
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line.text.starts_with(b"###"));
            if let Some((line_index, _)) = versions.nth(CHANGELOG_VERSIONS_LIMIT) {
                text.lines.truncate(line_index - 2);
            }
        });
    }
}

impl TextfileSource for GameManual {
    fn caption(&self, this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        this.filename
            .with(|filename| get_string(stringid, [StringParameterData::String(filename)]))
    }

    fn before_after_load_text(this: &TextfileWindow<Self>) {
        if this
            .filename
            .with(|filename| filename == CHANGELOG_FILENAME)
        {
            Self::after_load_changelog(this);
        }
    }
}

/// `HelpWindow`: window class displaying the help window.
struct HelpWindow;

impl HelpWindow {
    /// The constructor.
    fn open(number: WindowNumber) -> WindowRef {
        new_window(
            &HELPWIN_DESC,
            |_| Self,
            |_, w| {
                w.init_nested(number);

                for (filename, subdir, button_widget) in [
                    (README_FILENAME, Subdirectory::BASE_DIR, WID_HW_README),
                    (CHANGELOG_FILENAME, Subdirectory::BASE_DIR, WID_HW_CHANGELOG),
                    (
                        KNOWN_BUGS_FILENAME,
                        Subdirectory::BASE_DIR,
                        WID_HW_KNOWN_BUGS,
                    ),
                    (LICENSE_FILENAME, Subdirectory::BASE_DIR, WID_HW_LICENSE),
                    (FONTS_FILENAME, Subdirectory::DOCS_DIR, WID_HW_FONTS),
                ] {
                    // `EnableTextfileButton`
                    let found = find_game_manual_file_path(filename, subdir).is_some();
                    w.set_widget_disabled_state(button_widget, !found);
                }
            },
        )
    }
}

impl WindowHandler for HelpWindow {
    fn on_click(&self, _w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_HW_README => GameManual::open(README_FILENAME, Subdirectory::BASE_DIR),
            WID_HW_CHANGELOG => GameManual::open(CHANGELOG_FILENAME, Subdirectory::BASE_DIR),
            WID_HW_KNOWN_BUGS => GameManual::open(KNOWN_BUGS_FILENAME, Subdirectory::BASE_DIR),
            WID_HW_LICENSE => GameManual::open(LICENSE_FILENAME, Subdirectory::BASE_DIR),
            WID_HW_FONTS => GameManual::open(FONTS_FILENAME, Subdirectory::DOCS_DIR),
            WID_HW_WEBSITE => open_browser(WEBSITE_LINK),
            WID_HW_WIKI => open_browser(WIKI_LINK),
            WID_HW_BUGTRACKER => open_browser(BUGTRACKER_LINK),
            WID_HW_COMMUNITY => open_browser(COMMUNITY_LINK),
            _ => {}
        }
    }
}

/// `WidgetDimensions::unscaled.hsep_wide`, as `SetPIP` takes it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the distance to uint8_t"
)]
const HSEP_WIDE: u8 = WidgetDimensions::UNSCALED.hsep_wide as u8;

/// `_nested_helpwin_widgets`.
#[rustfmt::skip]
const NESTED_HELPWIN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_HELP_WINDOW_CAPTION, STR_NULL),
    end_container(),

    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, HSEP_WIDE, 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_HELP_WINDOW_WEBSITES, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_WEBSITE), set_string_tip(STR_HELP_WINDOW_MAIN_WEBSITE, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_WIKI), set_string_tip(STR_HELP_WINDOW_MANUAL_WIKI, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_BUGTRACKER), set_string_tip(STR_HELP_WINDOW_BUGTRACKER, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_COMMUNITY), set_string_tip(STR_HELP_WINDOW_COMMUNITY, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
            end_container(),

            nwidget(WidgetType::WWT_FRAME, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_HELP_WINDOW_DOCUMENTS, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_README), set_string_tip(STR_HELP_WINDOW_README, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_CHANGELOG), set_string_tip(STR_HELP_WINDOW_CHANGELOG, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_KNOWN_BUGS), set_string_tip(STR_HELP_WINDOW_KNOWN_BUGS, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_LICENSE), set_string_tip(STR_HELP_WINDOW_LICENSE, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_HW_FONTS), set_string_tip(STR_HELP_WINDOW_FONTS, STR_NULL), set_minimal_size(128, 12), set_fill(1, 0),
            end_container(),
        end_container(),
    end_container(),
];

/// `_helpwin_desc`.
pub(crate) static HELPWIN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_HELPWIN,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_HELPWIN_WIDGETS,
);

/// `ShowHelpWindow`.
pub(crate) fn show_help_window() {
    allocate_window_desc_front(&HELPWIN_DESC, WindowNumber::from_base(0), HelpWindow::open);
}

/// [`show_help_window`] for the title menu, which is still C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_help_window() {
    show_help_window();
}
