/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SurveyLibraries` of `survey.cpp`.
//!
//! Each library has a file of its own, which alone names its feature: CI checks every two features
//! that one file names together (`tools/check-rust-workspace.py`), and no row depends on another.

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

/// A library's key and its version.
type Row = (&'static str, Value);

/// `SurveyLibraries`: convert compiled libraries information to JSON. Without a library the value
/// stays null.
pub(crate) fn survey_libraries(survey: &mut Value) {
    let libraries = [
        allegro::rows(),
        fontconfig::rows(),
        freetype::rows(),
        harfbuzz::rows(),
        icu::rows(),
        lzma::rows(),
        lzo::rows(),
        sdl2::rows(),
        zlib::rows(),
        curl::rows(),
    ];
    for (key, version) in libraries.into_iter().flatten() {
        survey.set(key, version);
    }
}
