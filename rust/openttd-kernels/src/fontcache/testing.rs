/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Test-only: the font settings.

use super::fcsettings;

/// `_fcsettings.global_aa = true`.
#[expect(
    unsafe_code,
    reason = "a store to the static of the test's own process"
)]
pub(crate) fn set_global_aa() {
    // SAFETY: Each test has its own process.
    unsafe { (*fcsettings()).global_aa = true };
}

/// Load `file` of the game's own fonts in the size and in the size of `pixels`.
#[cfg(windows)]
#[expect(unsafe_code, reason = "stores to the static of the test's own process")]
pub(crate) fn load_file(fs: crate::gfx_type::FontSize, file: &str, pixels: u32) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/baseset");
    let name = crate::stdio::fs2ottd(folder.join(file).as_os_str());
    let setting = super::get_font_cache_sub_setting(fs);
    // SAFETY: Each test has its own process.
    unsafe {
        (*setting).font = crate::industrytype::NativeVec::from_vec(name);
        (*setting).size = pixels;
    }
    super::load_font_caches(crate::gfx_type::FontSizes::from_element(fs));
}
