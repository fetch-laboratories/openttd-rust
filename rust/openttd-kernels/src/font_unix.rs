/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to font handling on Unix/Fontconfig (`os/unix/font_unix.cpp`).
//!
//! Contract: as the font caches', [`crate::fontcache`].

use crate::byte_strings::native_str_equals_ignore_case;
use crate::debug::{Bytes, debug};
use crate::fontcache::load_font_caches;
use crate::fontconfig::{
    self, Config, FC_DUAL, FC_FAMILY, FC_FILE, FC_INDEX, FC_MONO, FC_SLANT, FC_SPACING, FC_STYLE,
    FC_WEIGHT, FC_WEIGHT_MEDIUM, FC_WEIGHT_NORMAL, Pattern,
};
use crate::freetype::{Error, Face, c_str};
use crate::gfxinit::show_info;
use crate::services_assert::native_assert;
use crate::strings::MissingGlyphSearcher;
use std::ptr;

/// `ToFcString`: the text with the NUL that [`c_str`] looks for.
fn to_fc_string(str: &[u8]) -> Vec<u8> {
    [str, b"\0"].concat()
}

/// `SplitFontFamilyAndStyle`: split the font name into the font family and style. These fields
/// are separated by a comma, but the style does not necessarily need to exist.
fn split_font_family_and_style(font_name: &[u8]) -> (&[u8], &[u8]) {
    let Some(separator) = font_name.iter().position(|&c| c == b',') else {
        return (font_name, b"");
    };
    let style = &font_name[separator + 1..];
    let begin = style.iter().position(|c| !b"\t ".contains(c));
    (
        &font_name[..separator],
        begin.map_or(b"", |begin| &style[begin..]),
    )
}

/// `GetFontByFaceName`: load a `FreeType` font face with the given font name.
pub(crate) fn get_font_by_face_name(font_name: &[u8]) -> Result<Face, Error> {
    let err = Err(Error::CANNOT_OPEN_RESOURCE);

    if !fontconfig::init() {
        show_info(b"Unable to load font configuration");
        return err;
    }

    let fc_instance = Config::reference();
    native_assert!(fc_instance.is_some());

    // Split & strip the font's style
    let (font_family, font_style) = split_font_family_and_style(font_name);

    // Resolve the name and populate the information structure
    let mut pat = Pattern::create();
    if !font_family.is_empty() {
        pat.add_string(FC_FAMILY, c_str(&to_fc_string(font_family)));
    }
    if !font_style.is_empty() {
        pat.add_string(FC_STYLE, c_str(&to_fc_string(font_style)));
    }
    pat.substitute();
    let Some(font_match) = pat.font_match() else {
        return err;
    };
    let font = font_match.font();

    // Try the new filename
    let Some(file) = font.get_string(FC_FILE) else {
        return err;
    };
    let Some(family) = font.get_string(FC_FAMILY) else {
        return err;
    };
    let Some(style) = font.get_string(FC_STYLE) else {
        return err;
    };
    let mut index = 0;
    if !font.get_integer(FC_INDEX, &mut index) {
        return err;
    }

    // The correct style?
    if !font_style.is_empty() && !native_str_equals_ignore_case(font_style, style.to_bytes()) {
        return err;
    }

    // Font config takes the best shot, which, if the family name is spelled
    // wrongly a 'random' font, so check whether the family name is the
    // same as the supplied name
    if native_str_equals_ignore_case(font_family, family.to_bytes()) {
        return Face::new(file, index);
    }

    err
}

/// `GetPreferredWeightDistance`: get distance between font weight and preferred font weights.
/// Returns the distance from the preferred weight, where lower values are preferred.
const fn get_preferred_weight_distance(weight: i32) -> i32 {
    // Prefer a font between normal and medium weight.
    const PREFERRED_WEIGHT_MIN: i32 = FC_WEIGHT_NORMAL;
    const PREFERRED_WEIGHT_MAX: i32 = FC_WEIGHT_MEDIUM;

    if weight < PREFERRED_WEIGHT_MIN {
        return (weight - PREFERRED_WEIGHT_MIN).abs();
    }
    if weight > PREFERRED_WEIGHT_MAX {
        return weight - PREFERRED_WEIGHT_MAX;
    }
    0
}

/// `FontConfigFindFallbackFont`: set the font settings to the best installed font that has every
/// glyph the searcher needs, and load it. Returns whether there is one.
pub(crate) fn font_config_find_fallback_font(
    language_isocode: &[u8],
    searcher: &MissingGlyphSearcher<'_>,
) -> bool {
    if !fontconfig::init() {
        return false;
    }

    let fc_instance = Config::reference();
    native_assert!(fc_instance.is_some());

    // Fontconfig doesn't handle full language isocodes, only the part
    // before the _ of e.g. en_GB is used, so "remove" everything after
    // the _.
    let end = language_isocode.iter().position(|&c| c == b'_');
    let language = &language_isocode[..end.unwrap_or(language_isocode.len())];
    let lang = to_fc_string(&[b":lang=", language].concat());

    // First create a pattern to match the wanted language.
    let pat = Pattern::parse(c_str(&lang));
    // Get the list of filenames matching the wanted language.
    // We only want to know these attributes.
    let objects = [FC_FILE, FC_INDEX, FC_SPACING, FC_SLANT, FC_WEIGHT];
    let Some(fs) = pat.font_list(&objects) else {
        return false;
    };

    // The weight distance, file and index of the best font so far.
    let mut best = None;

    for font in fs.fonts() {
        let Some(file) = font.get_string(FC_FILE) else {
            continue;
        };

        // A font without one of these properties keeps the value of the one before.
        let mut value = 0;

        // Get a font with the right spacing.
        font.get_integer(FC_SPACING, &mut value);
        if searcher.monospace() != (value == FC_MONO) && value != FC_DUAL {
            continue;
        }

        // Do not use those that explicitly say they're slanted.
        font.get_integer(FC_SLANT, &mut value);
        if value != 0 {
            continue;
        }

        // We want a font near to medium weight.
        font.get_integer(FC_WEIGHT, &mut value);
        let weight = get_preferred_weight_distance(value);
        if best.is_some_and(|(best_weight, _, _)| weight > best_weight) {
            continue;
        }

        // Possible match based on attributes, get index.
        let mut index = 0;
        if !font.get_integer(FC_INDEX, &mut index) {
            continue;
        }

        searcher.set_font_names(file.to_bytes(), ptr::from_ref(&index).cast());

        let missing = searcher.find_missing_glyphs();
        debug!(
            fontcache,
            1,
            "Font \"{}\" misses{} glyphs",
            Bytes(file.to_bytes()),
            if missing { "" } else { " no" }
        );

        if !missing {
            best = Some((weight, file, index));
        }
    }

    let Some((_, best_font, best_index)) = best else {
        return false;
    };

    searcher.set_font_names(best_font.to_bytes(), ptr::from_ref(&best_index).cast());
    load_font_caches(searcher.font_sizes());
    true
}
