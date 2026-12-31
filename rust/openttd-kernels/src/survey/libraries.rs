/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SurveyLibraries` of `survey.cpp`.
//!
//! Each library has a file of its own, which alone names its feature: CI checks every two features
//! that one file names together (`tools/check-rust-workspace.py`), and no library here depends on another.

mod allegro;
mod curl;
mod fontconfig;
mod freetype;
mod harfbuzz;
mod icu;
mod lzma;
mod lzo;
mod sdl2;
mod zlib;

use crate::json::Value;

/// `SurveyLibraries`: convert compiled libraries information to JSON. Without a library the value
/// stays null.
pub(crate) fn survey_libraries(survey: &mut Value) {
    allegro::survey(survey);
    fontconfig::survey(survey);
    freetype::survey(survey);
    harfbuzz::survey(survey);
    icu::survey(survey);
    lzma::survey(survey);
    lzo::survey(survey);
    sdl2::survey(survey);
    zlib::survey(survey);
    curl::survey(survey);
}
