/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the Network Content related GUIs (`network_content_gui.cpp`): the window of a
//! readme, a changelog or a license beside a content. The others are still C++ (#1519).

use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::gui_api::{
    ContentInfo, ContentType, TextfileType, WindowRecord, WindowRef, get_content_info_sub_dir,
    get_string, terminate_thrown,
};
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_CONTENT_TYPE_AI, STR_CONTENT_TYPE_AI_LIBRARY, STR_CONTENT_TYPE_BASE_GRAPHICS,
    STR_CONTENT_TYPE_BASE_MUSIC, STR_CONTENT_TYPE_BASE_SOUNDS, STR_CONTENT_TYPE_GAME_SCRIPT,
    STR_CONTENT_TYPE_GS_LIBRARY, STR_CONTENT_TYPE_HEIGHTMAP, STR_CONTENT_TYPE_NEWGRF,
    STR_CONTENT_TYPE_SCENARIO,
};

/// `ContentTextfileWindow`: window for displaying the textfile of an item in the content list.
#[derive(Debug)]
struct ContentTextfile {
    /// View the textfile of this `ContentInfo`, which the content client keeps.
    ci: *const ContentInfo,
}

impl ContentTextfile {
    #[expect(unsafe_code, reason = "borrows the live content")]
    fn content(&self) -> &ContentInfo {
        // SAFETY: Only the constructor and the drawing of the caption read the content.
        // `ShowNetworkContentListWindow` frees the contents of the client just before it closes the
        // list, the parent of this window. It asks for the next list between the two, which draws
        // nothing, and to close this window reads no caption.
        unsafe { &*self.ci }
    }

    /// `GetTypeString`.
    fn get_type_string(ci: &ContentInfo) -> StringID {
        match ci.r#type() {
            ContentType::CONTENT_TYPE_NEWGRF => STR_CONTENT_TYPE_NEWGRF,
            ContentType::CONTENT_TYPE_BASE_GRAPHICS => STR_CONTENT_TYPE_BASE_GRAPHICS,
            ContentType::CONTENT_TYPE_BASE_SOUNDS => STR_CONTENT_TYPE_BASE_SOUNDS,
            ContentType::CONTENT_TYPE_BASE_MUSIC => STR_CONTENT_TYPE_BASE_MUSIC,
            ContentType::CONTENT_TYPE_AI => STR_CONTENT_TYPE_AI,
            ContentType::CONTENT_TYPE_AI_LIBRARY => STR_CONTENT_TYPE_AI_LIBRARY,
            ContentType::CONTENT_TYPE_GAME => STR_CONTENT_TYPE_GAME_SCRIPT,
            ContentType::CONTENT_TYPE_GAME_LIBRARY => STR_CONTENT_TYPE_GS_LIBRARY,
            ContentType::CONTENT_TYPE_SCENARIO => STR_CONTENT_TYPE_SCENARIO,
            ContentType::CONTENT_TYPE_HEIGHTMAP => STR_CONTENT_TYPE_HEIGHTMAP,
            _ => not_reached(),
        }
    }
}

impl TextfileSource for ContentTextfile {
    fn caption(&self, _this: &TextfileWindow<Self>, stringid: StringID) -> Vec<u8> {
        let ci = self.content();
        let content_type = StringParameterData::Integer(Self::get_type_string(ci).base().into());
        let name = StringParameterData::String(&ci.name);
        get_string(stringid, [content_type, name])
    }
}

/// `ShowContentTextfileWindow`: open the window of the textfile of a content, which stays until
/// `parent` closes.
fn show_content_textfile_window(
    parent: WindowRef,
    file_type: TextfileType,
    ci: *const ContentInfo,
) {
    close_textfile_of(parent, file_type);
    let source = ContentTextfile { ci };
    TextfileWindow::open(Some(parent), file_type, source, |this, w| {
        let ci = this.source().content();
        let Some(textfile) = ci.get_textfile(file_type) else {
            terminate_thrown("std::bad_optional_access", "bad optional access");
        };
        this.load_textfile(w, &textfile, get_content_info_sub_dir(ci.r#type()));
    });
}

/// [`show_content_textfile_window`] for the list of contents, which is still C++.
///
/// # Safety
/// `parent` is the live window of the list, and `ci` a live content of the client.
#[expect(unsafe_code, reason = "a C ABI export over the caller's content")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_content_textfile_window(
    parent: *mut WindowRecord,
    file_type: TextfileType,
    ci: *const ContentInfo,
) {
    show_content_textfile_window(WindowRef::new(parent), file_type, ci);
}
