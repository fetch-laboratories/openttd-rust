/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic functions for replacing base graphics data (`base_media_graphics.h`), with the bodies
//! of `gfxinit.cpp` that belong to a graphics set. [`crate::base_media_base`] states the contract.

use crate::base_media_base::{BaseSet, ChecksumResult, MD5File, Set};
use crate::base_media_func::{BaseMedia, check_md5, fill_set_details, get_mandatory_item};
use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_type::PaletteType;
use crate::industrytype::NativeVec;
use crate::ini_type::{IniItem, IniLoadFile};
use crate::newgrf_config::{
    GRFConfig, GRFPalette, fill_grf_details, grf_get_size_of_data_section, new_config,
};
use crate::services_assert::native_assert;

/// `GraphicsFileType`: types of graphics in the base graphics set, as positions in its files.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct GraphicsFileType(u8);
impl GraphicsFileType {
    /// Base sprites for all climates
    pub(crate) const GFT_BASE: Self = Self(0);
    /// Logos, landscape icons and original terrain generator sprites
    pub(crate) const GFT_LOGOS: Self = Self(1);
    /// Landscape replacement sprites for arctic
    pub(crate) const GFT_ARCTIC: Self = Self(2);
    /// Extra sprites that were not part of the original sprites
    pub(crate) const GFT_EXTRA: Self = Self(5);

    /// The position in `files`.
    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// `BlitterType`: blitter type for base graphics sets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlitterType(u8);
impl BlitterType {
    /// Base set has 8 bpp sprites only.
    pub const BLT_8BPP: Self = Self(0);
    /// Base set has both 8 bpp and 32 bpp sprites.
    pub const BLT_32BPP: Self = Self(1);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `GraphicsSet`: all data of a graphics set.
    #[derive(Debug)]
    "OpenTTDGraphicsSet" ["base_media_graphics"] => pub struct GraphicsSet {
        /// `BaseSet<GraphicsSet>`.
        pub base: BaseSet => "OpenTTDBaseSet",
        /// Parameters for extra GRF: a config the set owns, null until it is first asked for.
        /// Only a set of a list is asked, which is never freed.
        pub extra_cfg: *mut GRFConfig,
        /// Palette of this graphics set
        pub palette: PaletteType => "PaletteType",
        /// Blitter of this graphics set
        pub blitter: BlitterType => "BlitterType",
    }
    /// `BaseGraphics::Ini`: values loaded from config file.
    #[derive(Debug)]
    "OpenTTDBaseGraphicsIni" ["base_media_graphics"] => pub struct Ini {
        /// The name of the set.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// unique key for base set
        pub shortname: u32,
        /// version of the extra GRF
        pub extra_version: u32,
        /// parameters for the extra GRF
        pub extra_params: NativeVec<u32> => "RustVector<uint32_t>",
    }
}

/// `BaseGraphics::ini_data`, which C++ reads in place.
pub(crate) static INI_DATA: GameState<Ini> = GameState::new(Ini {
    name: NativeVec::new(),
    shortname: 0,
    extra_version: 0,
    extra_params: NativeVec::new(),
});

/// `BaseMedia<GraphicsSet>`.
static MEDIA: BaseMedia<GraphicsSet> = BaseMedia::new();

impl Set for GraphicsSet {
    /// `_graphics_file_names`: names corresponding to the `GraphicsFileType`.
    const FILENAMES: &'static [&'static str] =
        &["base", "logos", "arctic", "tropical", "toyland", "extra"];
    const SEARCH_IN_TARS: bool = true;
    const SET_TYPE: &'static str = "graphics";
    const EXTENSION: &'static [u8] = b".obg"; // OpenTTD Base Graphics

    fn new() -> Self {
        Self {
            base: BaseSet::new(Self::FILENAMES.len()),
            extra_cfg: std::ptr::null_mut(),
            palette: PaletteType::PAL_DOS,
            blitter: BlitterType::BLT_8BPP,
        }
    }

    fn base(&self) -> &BaseSet {
        &self.base
    }

    fn fill_set_details(&mut self, ini: &IniLoadFile, path: &[u8], full_filename: &[u8]) -> bool {
        let check = Self::check_md5;
        if !fill_set_details::<Self>(&mut self.base, ini, path, full_filename, false, check) {
            return false;
        }

        let metadata = ini.group(b"metadata");
        // already checked by the inherited FillSetDetails.
        native_assert!(metadata.is_some());
        let Some(metadata) = metadata else {
            return false;
        };

        let Some(palette) = get_mandatory_item::<Self>(full_filename, metadata, "palette") else {
            return false;
        };
        self.palette = if matches!(palette[0], b'D' | b'd') {
            PaletteType::PAL_DOS
        } else {
            PaletteType::PAL_WINDOWS
        };

        // Get optional blitter information.
        let blitter = metadata.item(b"blitter").and_then(IniItem::value);
        self.blitter = if blitter.unwrap_or_default().starts_with(b"3") {
            BlitterType::BLT_32BPP
        } else {
            BlitterType::BLT_8BPP
        };

        true
    }

    #[expect(unsafe_code, reason = "two live sets (the trait's contract)")]
    fn copy_compatible_config(set: *mut Self, src: *const Self) {
        // SAFETY: The trait's contract; the load ends with its statement.
        let src_cfg = unsafe { (*src).extra_cfg };
        // SAFETY: The set owns its live config; the borrow ends with the condition.
        if src_cfg.is_null() || unsafe { (*src_cfg).param.is_empty() } {
            return;
        }
        let dest_cfg = get_or_create_extra_config(set);
        // SAFETY: As above; the two sets own distinct configs, and nothing here calls out.
        let (dest_cfg, src_cfg) = unsafe { (&mut *dest_cfg, &*src_cfg) };
        if dest_cfg.is_compatible(src_cfg.version) {
            return;
        }
        dest_cfg.copy_params(src_cfg);
    }

    fn is_better(best: &Self, current: &Self) -> bool {
        // Not being a fallback is better.
        if best.base.fallback && !current.base.fallback {
            return true;
        }
        // Having more valid files is better.
        if best.base.valid_files < current.base.valid_files {
            return true;
        }
        // Having (essentially) fewer valid files is worse.
        if best.base.valid_files != current.base.valid_files {
            return false;
        }
        // Having a later version of the same base set is better.
        if best.base.shortname == current.base.shortname
            && best.base.version.as_slice() < current.base.version.as_slice()
        {
            return true;
        }
        // The DOS palette is the better palette.
        best.palette != PaletteType::PAL_DOS && current.palette == PaletteType::PAL_DOS
    }

    fn media() -> &'static BaseMedia<Self> {
        &MEDIA
    }
}

impl GraphicsSet {
    /// `GetExtraConfig`: parameters for extra GRF, or `None` where nothing asked for them yet.
    #[expect(
        unsafe_code,
        reason = "returns a shared reference to the live config owned by the set"
    )]
    pub(crate) fn extra_config(&self) -> Option<&GRFConfig> {
        // SAFETY: The set owns its extra config once created and never frees it while alive.
        unsafe { self.extra_cfg.as_ref() }
    }

    /// `CheckMD5`: calculate and check the MD5 hash of the supplied GRF, looked for in `subdir`:
    /// `CR_MATCH` if the MD5 hash matches, `CR_MISMATCH` if it does not and `CR_NO_FILE` if the
    /// file misses.
    pub(crate) fn check_md5(file: &MD5File, subdir: Subdirectory) -> ChecksumResult {
        let mut size = 0;
        let Some(mut f) = fio_fopen_file(&file.filename, b"rb", subdir, Some(&mut size)) else {
            return ChecksumResult::CR_NO_FILE;
        };

        let max = grf_get_size_of_data_section(&mut f);

        check_md5(file, subdir, max)
    }
}

/// `BaseGraphics::GetUsedSet()`.
#[must_use]
pub fn used_graphics_set() -> *const GraphicsSet {
    MEDIA.get_used_set()
}

/// `BaseGraphics::SetSet(BaseGraphics::GetSet(index))`.
#[expect(
    clippy::must_use_candidate,
    reason = "settings_gui ignores the return value of BaseGraphics::SetSet"
)]
pub fn set_graphics_set_by_index(index: i32) -> bool {
    let set = MEDIA.get_set(index);
    MEDIA.set_set(set)
}

/// `GetOrCreateExtraConfig`: return configuration for the extra GRF, or lazily create it. `set`
/// is a live set that no borrow reaches.
#[expect(unsafe_code, reason = "a live set and the config it owns")]
#[must_use]
pub fn get_or_create_extra_config(set: *const GraphicsSet) -> *mut GRFConfig {
    // SAFETY: This function's contract; the load ends with its statement.
    let extra_cfg = unsafe { (*set).extra_cfg };
    if !extra_cfg.is_null() {
        return extra_cfg;
    }

    // SAFETY: As above; the borrow ends with the copy.
    let filename = unsafe { &(*set).base.files }[GraphicsFileType::GFT_EXTRA.index()]
        .filename
        .to_vec();
    let mut config = GRFConfig::new(NativeVec::from_vec(filename));

    // We know the palette of the base set, so if the base NewGRF is not setting one, use the
    // palette of the base set and not the global one which might be the wrong palette for this
    // base NewGRF. The value set here might be overridden via action14 later.
    // SAFETY: As above; one load.
    match unsafe { (*set).palette } {
        PaletteType::PAL_DOS => config.palette |= GRFPalette::GRFP_GRF_DOS.to_underlying(),
        PaletteType::PAL_WINDOWS => config.palette |= GRFPalette::GRFP_GRF_WINDOWS.to_underlying(),
        _ => {}
    }
    let extra_cfg = new_config(config);
    // SAFETY: As above; the original's member is mutable, and no reference covers it.
    unsafe { (*set.cast_mut()).extra_cfg = extra_cfg };
    let grf = crate::gfxinit::grf_services();
    fill_grf_details(grf, extra_cfg, false, Subdirectory::BASESET_DIR);
    extra_cfg
}

/// `IsConfigurable`. `set` is as in [`get_or_create_extra_config`].
#[expect(unsafe_code, reason = "the config the set owns")]
#[must_use]
pub fn is_configurable(set: *const GraphicsSet) -> bool {
    let cfg = get_or_create_extra_config(set);
    // This check is more strict than the one for NewGRF Settings.
    // There are no legacy basesets with parameters, but without Action14
    // SAFETY: The set owns its live config; the borrow ends with the statement.
    !unsafe { (*cfg).param_info.is_empty() }
}

/// [`get_or_create_extra_config`] for C++.
///
/// # Safety
/// `set` is a live set of the list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live set")]
pub unsafe extern "C" fn openttd_rust_graphics_set_extra_config(
    set: *const GraphicsSet,
) -> *mut GRFConfig {
    get_or_create_extra_config(set)
}

/// [`is_configurable`] for C++.
///
/// # Safety
/// As [`openttd_rust_graphics_set_extra_config`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live set")]
pub unsafe extern "C" fn openttd_rust_graphics_set_is_configurable(set: *const GraphicsSet) -> u8 {
    u8::from(is_configurable(set))
}
