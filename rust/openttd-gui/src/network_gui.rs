/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the Network related GUIs (`network_gui.cpp`): the window that previews the
//! survey. The others are still C++ (#1519).

use crate::textfile_gui::{TextfileSource, TextfileWindow, close_textfile_of};
use openttd_kernels::gui_api::{TextfileType, WindowRecord, WindowRef};
use openttd_kernels::services::ByteSpan;

/// `SurveyResultTextfileWindow`: window for displaying the textfile of a survey result.
#[derive(Debug)]
struct SurveyResultTextfile;

impl TextfileSource for SurveyResultTextfile {}

/// The start of `ShowSurveyResultTextfileWindow`: open the window without a text. The survey is
/// still C++, and the original makes its text once the window is there.
/// [`openttd_rust_survey_result_textfile_load`] follows. `parent` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_survey_result_textfile_open(
    parent: *mut WindowRecord,
) -> *mut WindowRecord {
    let parent = WindowRef::new(parent);
    let file_type = TextfileType::TFT_SURVEY_RESULT;
    close_textfile_of(parent, file_type);
    TextfileWindow::open(Some(parent), file_type, SurveyResultTextfile, |_, _| {}).as_ptr()
}

/// The rest of the constructor of `SurveyResultTextfileWindow`: show the text of the survey.
///
/// # Safety
/// `w` came from [`openttd_rust_survey_result_textfile_open`] just before, and `result` views live
/// bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_survey_result_textfile_load(
    w: *mut WindowRecord,
    result: ByteSpan,
) {
    let w = WindowRef::new(w);
    // SAFETY: This function's contract.
    let result = unsafe { result.bytes() };
    w.with_state(|this: &TextfileWindow<SurveyResultTextfile>| this.load_text(w, result))
        .expect("the window of a survey");
    w.invalidate_data(0, true);
}
