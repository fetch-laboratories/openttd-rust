/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for settings (`settings_gui.cpp`): the window of a readme, a changelog or a license beside a
//! base set, and the custom currency window. `GameOptionsWindow` is still C++ (#1517).

pub(crate) mod custom_currency;

use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::gui_api::{
    BaseSet, Subdirectory, TextfileType, WindowRecord, WindowRef, get_string, terminate_thrown,
};
use openttd_kernels::strings_type::{StringID, StringParameterData};

/// `BaseSetTextfileWindow`: window for displaying the textfile of a `BaseSet`.
#[derive(Debug)]
struct BaseSetTextfile {
    /// Name of the content.
    name: Vec<u8>,
    /// `STR_CONTENT_TYPE_xxx` for title.
    content_type: StringID,
}

impl TextfileSource for BaseSetTextfile {
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let content_type = StringParameterData::Integer(self.content_type.base().into());
        let name = StringParameterData::String(&self.name);
        get_string(stringid, [content_type, name])
    }
}

/// `ShowBaseSetTextfileWindow`: open the `BaseSet` version of the textfile window. `file_type` is
/// the type of textfile to display, `baseset` the `BaseSet` to use, and `content_type`
/// `STR_CONTENT_TYPE_xxx` for title.
fn show_base_set_textfile_window(
    parent: WindowRef,
    file_type: TextfileType,
    baseset: &BaseSet,
    content_type: StringID,
) {
    close_textfile_of(parent, file_type);
    let Some(textfile) = baseset.get_textfile(file_type) else {
        terminate_thrown("std::bad_optional_access", "bad optional access");
    };
    let source = BaseSetTextfile {
        name: baseset.name().to_vec(),
        content_type,
    };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        this.load_textfile(w, &textfile, Subdirectory::BASESET_DIR);
    });
}

/// [`show_base_set_textfile_window`] for the window of the game options, which is still C++.
/// `parent` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_base_set_textfile_window(
    parent: *mut WindowRecord,
    file_type: TextfileType,
    baseset: &BaseSet,
    content_type: StringID,
) {
    show_base_set_textfile_window(WindowRef::new(parent), file_type, baseset, content_type);
}
