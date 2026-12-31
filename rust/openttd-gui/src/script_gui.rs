/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Window for configuring the Script (`script_gui.cpp`): the window of a readme, a changelog or a
//! license beside a script. The others are still C++ (#1518).

use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gui_api::{
    ScriptConfig, ScriptSettingSource, Subdirectory, TextfileType, WindowRecord, WindowRef,
    get_ai_config, get_game_config, get_string,
};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{STR_CONTENT_TYPE_AI, STR_CONTENT_TYPE_GAME_SCRIPT};

/// `GetConfig`: the config of a slot, for one use.
#[expect(unsafe_code, reason = "borrows the slot's record")]
fn with_config<R>(slot: CompanyID, read: impl FnOnce(&ScriptConfig) -> R) -> R {
    let config = if slot == CompanyID::OWNER_DEITY {
        get_game_config(ScriptSettingSource::SSS_DEFAULT)
    } else {
        get_ai_config(slot, ScriptSettingSource::SSS_DEFAULT)
    };
    // SAFETY: The slot has a config, which nothing changes before the closure ends.
    read(unsafe { &*config })
}

/// `ScriptTextfileWindow`: window for displaying the textfile of a AI.
#[derive(Debug)]
struct ScriptTextfile {
    /// View the textfile of this `CompanyID` slot.
    slot: CompanyID,
}

impl TextfileSource for ScriptTextfile {
    #[expect(unsafe_code, reason = "borrows the record of the script")]
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let content_type = if self.slot == CompanyID::OWNER_DEITY {
            STR_CONTENT_TYPE_GAME_SCRIPT
        } else {
            STR_CONTENT_TYPE_AI
        };
        with_config(self.slot, |config| {
            // SAFETY: Null, or a record of the scanner. A scan that frees it resets the slot's config
            // before a caption is drawn again.
            let info = unsafe { config.get_info().as_ref() };
            let info = info.expect("a slot whose text is shown has a script");
            get_string(
                stringid,
                [
                    StringParameterData::Integer(content_type.base().into()),
                    StringParameterData::String(info.get_name()),
                ],
            )
        })
    }

    fn on_invalidate_data(this: &TextfileWindow<Self>, w: WindowRef, _gui_scope: bool) {
        let slot = this.source().slot;
        let textfile = with_config(slot, |config| config.get_textfile(this.file_type, slot));
        if let Some(textfile) = textfile {
            let dir = if slot == CompanyID::OWNER_DEITY {
                Subdirectory::GAME_DIR
            } else {
                Subdirectory::AI_DIR
            };
            this.load_textfile(w, &textfile, dir);
        } else {
            w.close(0);
        }
    }
}

/// `ShowScriptTextfileWindow`: open the Script version of the textfile window. `file_type` is the
/// type of textfile to display, and `slot` the slot the Script is using.
fn show_script_textfile_window(parent: WindowRef, file_type: TextfileType, slot: CompanyID) {
    close_textfile_of(parent, file_type);
    let source = ScriptTextfile { slot };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        ScriptTextfile::on_invalidate_data(this, w, true);
    });
}

/// [`show_script_textfile_window`] for the windows of the scripts, which are still C++. `parent` is a
/// live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_script_textfile_window(
    parent: *mut WindowRecord,
    file_type: TextfileType,
    slot: CompanyID,
) {
    show_script_textfile_window(WindowRef::new(parent), file_type, slot);
}
