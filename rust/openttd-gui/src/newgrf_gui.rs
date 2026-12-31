/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to change the settings of `NewGRF`s (`newgrf_gui.cpp`): the window of a readme, a changelog
//! or a license beside one. The others are still C++ (#1518).

use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::gui_api::{
    GRFConfig, Subdirectory, TextfileType, WindowRecord, WindowRef, get_string, terminate_thrown,
};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::STR_CONTENT_TYPE_NEWGRF;

/// `NewGRFTextfileWindow`: window for displaying the textfile of a `NewGRF`.
#[derive(Debug)]
struct NewGRFTextfile {
    /// View the textfile of this `GRFConfig`. The window that has the config is the parent, which
    /// closes this one before it frees the config.
    grf_config: *const GRFConfig,
}

impl NewGRFTextfile {
    #[expect(unsafe_code, reason = "borrows the live config")]
    fn config(&self) -> &GRFConfig {
        // SAFETY: As the member says.
        unsafe { &*self.grf_config }
    }
}

impl TextfileSource for NewGRFTextfile {
    #[expect(unsafe_code, reason = "a view of the config's name")]
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let content_type = StringParameterData::Integer(STR_CONTENT_TYPE_NEWGRF.base().into());
        // SAFETY: The name does not change while the string is made.
        let name = StringParameterData::String(unsafe { self.config().get_name().bytes() });
        get_string(stringid, [content_type, name])
    }
}

/// `ShowNewGRFTextfileWindow`: open the window of the textfile of a `NewGRF`. The config `c` stays
/// until `parent` closes the window.
fn show_newgrf_textfile_window(parent: WindowRef, file_type: TextfileType, c: *const GRFConfig) {
    close_textfile_of(parent, file_type);
    let source = NewGRFTextfile { grf_config: c };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        let Some(textfile) = this.source().config().get_textfile(file_type) else {
            terminate_thrown("std::bad_optional_access", "bad optional access");
        };
        this.load_textfile(w, &textfile, Subdirectory::NEWGRF_DIR);
    });
}

/// [`show_newgrf_textfile_window`] for the window of the settings, which is still C++.
///
/// # Safety
/// `parent` is a live window, which has the live config `c`.
#[expect(unsafe_code, reason = "a C ABI export over the caller's config")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_newgrf_textfile_window(
    parent: *mut WindowRecord,
    file_type: TextfileType,
    c: *const GRFConfig,
) {
    show_newgrf_textfile_window(WindowRef::new(parent), file_type, c);
}
