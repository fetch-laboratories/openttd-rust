/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_config.h` and `newgrf_config.cpp`: finding `NewGRFs` and configuring them, with the
//! scan for all of them.
//!
//! `GRFConfig`, `GRFError`, `GRFParameterInfo` and `GRFIdentifier` are defined here and read in
//! place by C++ through their generated declarations, with the four config lists
//! `_all_grfs`, `_grfconfig`, `_grfconfig_newgame` and `_grfconfig_static`. Rust allocates,
//! copies and frees every config; a list's elements are owned configs.
//!
//! The module's contract: every access holds the game-state mutex or runs during serialized
//! startup, as the original's globals do. A config or list pointer a caller passes names a
//! live record. A body walks a list by index and takes each element again after any call that
//! can change the list, and holds no reference to a config across a call into C++, the loader
//! or a window; a parameter's info may live in the same config as the parameters it changes,
//! so the two are reached through raw pointers.
use crate::base_bitset_type;
use crate::bitmath_func::{gb, sb, sb_u8};
use crate::debug::{Bytes, debug};
use crate::fileio_func::fio_check_file_exists;
use crate::fileio_func::scan::{FileScanner, Scan};
use crate::fileio_func::tar::tar_scanner_do_scan;
use crate::fileio_func::{TarScannerMode, TarScannerModes, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::industrytype::NativeVec;
use crate::md5::{MD5Hash, md5_of_file};
use crate::newgrf::GrfLoadingStage;
use crate::newgrf_text::get_grf_string_from_grf_text_wrapper;
use crate::newgrf_text_type::{GRFTextList, GRFTextWrapper};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::sprite_file_type::GRF_CONT_V2_SIG;
use crate::stdio::{FileHandle, SEEK_SET, position_to_size};
use crate::strings_type::StringID;
use crate::textfile_gui::get_textfile;
use crate::textfile_type::TextfileType;
use crate::window_openers::openers;
use crate::window_type::{
    GameOptionsInvalidationData, WindowClass, WindowNumber, WindowNumberEnum,
};
use std::ops::ControlFlow;

#[cfg(test)]
pub(crate) mod tests;

/// `GRFConfigFlag`: GRF config bit flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFConfigFlag(u8);
impl GRFConfigFlag {
    /// GRF file is an openttd-internal system grf
    pub const System: Self = Self(0);
    /// GRF file is unsafe for static usage
    pub const Unsafe: Self = Self(1);
    /// GRF file is used statically (can be used in any MP game)
    pub const Static: Self = Self(2);
    /// GRF file does not exactly match the requested GRF (different MD5SUM), but grfid matches)
    pub const Compatible: Self = Self(3);
    /// The data is copied from a grf in `_all_grfs`
    pub const Copy: Self = Self(4);
    /// GRF file is processed up to `GLS_INIT`
    pub const InitOnly: Self = Self(5);
    /// GRF file passed `GLS_RESERVE` stage
    pub const Reserved: Self = Self(6);
    /// GRF is unusable with this version of `OpenTTD`
    pub const Invalid: Self = Self(7);
}

/// `GRFConfigFlags`, `EnumBitSet<GRFConfigFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFConfigFlags(u8);
crate::strong_typedef_type::impl_base!(GRFConfigFlags, u8; from_base);
base_bitset_type::impl_enum_bitset!(GRFConfigFlags, GRFConfigFlag, u8; EMPTY, any, from_element, test, set_mut, reset_mut, set_to_mut, with);

/// `GRFStatus`: status of GRF.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFStatus(u8);
crate::enum_type::impl_underlying!(GRFStatus, u8; #[cfg(test)] to_underlying);
impl GRFStatus {
    /// The status of this grf file is unknown
    pub const GCS_UNKNOWN: Self = Self(0);
    /// GRF file is disabled
    pub const GCS_DISABLED: Self = Self(1);
    /// GRF file was not found in the local cache
    pub const GCS_NOT_FOUND: Self = Self(2);
    /// GRF file has been initialised
    pub const GCS_INITIALISED: Self = Self(3);
    /// GRF file has been activated
    pub const GCS_ACTIVATED: Self = Self(4);
}

/// `GRFBug`: encountered GRF bugs.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFBug(u8);
impl GRFBug {
    /// Length of rail vehicle changes when not inside a depot
    pub const VehLength: Self = Self(0);
    /// Articulated vehicles carry different cargoes resp. are differently refittable than
    /// specified in purchase list
    pub const VehRefit: Self = Self(1);
    /// Powered wagon changed poweredness state when not inside a depot
    pub const VehPoweredWagon: Self = Self(2);
    /// A callback returned an unknown/invalid result
    pub const UnknownCbResult: Self = Self(3);
    /// Capacity of vehicle changes when not refitting or arranging
    pub const VehCapacity: Self = Self(4);
}

/// `GRFBugs`, `EnumBitSet<GRFBug, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFBugs(u8);
base_bitset_type::impl_enum_bitset!(GRFBugs, GRFBug, u8; EMPTY, set, test);

/// `GRFListCompatibility`: status of post-gameload GRF compatibility check.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFListCompatibility(u8);
crate::enum_type::impl_underlying!(GRFListCompatibility, u8; to_underlying);
impl GRFListCompatibility {
    /// All GRF needed by game are present
    pub const GLC_ALL_GOOD: Self = Self(0);
    /// Compatible (eg. the same ID, but different checksum) GRF found in at least one case
    pub const GLC_COMPATIBLE: Self = Self(1);
    /// At least one GRF couldn't be found (higher priority than `GLC_COMPATIBLE`)
    pub const GLC_NOT_FOUND: Self = Self(2);
}

/// `GRFPalette`: information that can/has to be stored about a GRF's palette.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GRFPalette(u8);
crate::enum_type::impl_underlying!(GRFPalette, u8);
impl GRFPalette {
    /// The bit used for storing the palette to use.
    pub const GRFP_USE_BIT: Self = Self(0);
    /// The palette state is set to use the DOS palette.
    pub const GRFP_USE_DOS: Self = Self(0x0);
    /// The palette state is set to use the Windows palette.
    pub const GRFP_USE_WINDOWS: Self = Self(0x1);
    /// Bitmask to get only the use palette use states.
    pub const GRFP_USE_MASK: Self = Self(0x1);
    /// The `NewGRF` provided no information.
    pub const GRFP_GRF_UNSET: Self = Self(0x0 << 2);
    /// The `NewGRF` says the DOS palette can be used.
    pub const GRFP_GRF_DOS: Self = Self(0x1 << 2);
    /// The `NewGRF` says the Windows palette can be used.
    pub const GRFP_GRF_WINDOWS: Self = Self(0x2 << 2);
    /// The `NewGRF` says any palette can be used.
    pub const GRFP_GRF_ANY: Self = Self(Self::GRFP_GRF_DOS.0 | Self::GRFP_GRF_WINDOWS.0);
    /// Bitmask to get only the `NewGRF` supplied information.
    pub const GRFP_GRF_MASK: Self = Self::GRFP_GRF_ANY;
    /// The `NewGRF` provided no information or doesn't care about a 32 bpp blitter.
    pub const GRFP_BLT_UNSET: Self = Self(0x0 << 4);
    /// The `NewGRF` prefers a 32 bpp blitter.
    pub const GRFP_BLT_32BPP: Self = Self(0x1 << 4);
    /// Bitmask to only get the blitter information.
    pub const GRFP_BLT_MASK: Self = Self::GRFP_BLT_32BPP;
}

/// `GRFParameterType`: the possible types of a newgrf parameter.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GRFParameterType(u8);
crate::enum_type::impl_underlying!(GRFParameterType, u8; to_underlying, from_underlying);
impl GRFParameterType {
    /// The parameter allows a range of numbers, each of which can have a special name
    pub const PTYPE_UINT_ENUM: Self = Self(0);
    /// Invalid parameter type
    pub const PTYPE_END: Self = Self(2);
}

/// `FindGRFConfigMode`: method to find GRFs using `FindGRFConfig`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindGRFConfigMode(u8);
crate::enum_type::impl_underlying!(FindGRFConfigMode, u8; from_underlying);
impl FindGRFConfigMode {
    /// Only find Grfs matching md5sum
    pub const FGCM_EXACT: Self = Self(0);
    /// Find best compatible Grf wrt. `desired_version`
    pub const FGCM_COMPATIBLE: Self = Self(1);
    /// Find newest Grf
    pub const FGCM_NEWEST: Self = Self(2);
    /// Find newest Grf, ignoring Grfs with `GRFConfigFlag::Invalid` set
    pub const FGCM_NEWEST_VALID: Self = Self(3);
    /// Use first found
    pub const FGCM_ANY: Self = Self(4);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `GRFIdentifier`: basic data to distinguish a GRF. Used in the server list window
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "GRFIdentifier" ["newgrf_config"] => pub struct GRFIdentifier {
        /// GRF ID (defined by Action 0x08)
        pub grfid: u32,
        /// MD5 checksum of file to distinguish files with the same GRF ID (eg. newer version
        /// of GRF)
        pub md5sum: MD5Hash => "MD5Hash",
    }
    /// `GRFError`: information about why GRF had problems during initialisation.
    #[derive(Clone, Debug)]
    "GRFError" ["newgrf_config"] => pub struct GRFError {
        /// Custom message (if present)
        pub custom_message: NativeVec<u8> => "RustVector<uint8_t>",
        /// Additional data for message and `custom_message`
        pub data: NativeVec<u8> => "RustVector<uint8_t>",
        /// Default message
        pub message: StringID => "StringID",
        /// Info / Warning / Error / Fatal
        pub severity: StringID => "StringID",
        /// Line within `NewGRF` of error.
        pub nfo_line: u32,
        /// Values of GRF parameters to show for message and `custom_message`
        pub param_value: [u32; 2] => "std::array<uint32_t, 2>",
    }
    /// `GRFParameterInfo::ValueName`, the original's `std::pair<uint32_t, GRFTextList>`: a
    /// value and its name.
    #[derive(Clone, Debug)]
    "GRFParameterValueName" ["newgrf_config"] => pub struct GRFParameterValueName {
        /// The value.
        pub first: u32,
        /// Its name.
        pub second: GRFTextList => "GRFTextList",
    }
    /// `GRFParameterInfo`: information about one grf parameter.
    #[derive(Clone, Debug)]
    "GRFParameterInfo" ["newgrf_config"] => pub struct GRFParameterInfo {
        /// The name of this parameter
        pub name: GRFTextList => "GRFTextList",
        /// The description of this parameter
        pub desc: GRFTextList => "GRFTextList",
        /// The minimal value this parameter can have
        pub min_value: u32,
        /// The maximal value of this parameter
        pub max_value: u32,
        /// Default value of this parameter
        pub def_value: u32,
        /// The type of this parameter
        pub r#type: GRFParameterType => "GRFParameterType",
        /// GRF parameter to store content in
        pub param_nr: u8,
        /// First bit to use in the GRF parameter
        pub first_bit: u8,
        /// Number of bits to use for this parameter
        pub num_bit: u8,
        /// True if all values have a label.
        pub complete_labels: bool,
        /// Names for each value.
        pub value_names: NativeVec<GRFParameterValueName> => "RustVector<GRFParameterValueName>",
    }
    /// An element of `GRFConfig::param_info`, the original's
    /// `std::optional<GRFParameterInfo>`: whether the info is present, and the info. An empty
    /// element holds the info's member defaults with empty lists.
    #[derive(Clone, Debug)]
    "OptionalGRFParameterInfo" ["newgrf_config"] => pub struct OptionalGRFParameterInfo {
        /// `has_value()`.
        pub has_value: bool,
        /// `value()`.
        pub value: GRFParameterInfo,
    }
    /// `GRFConfig`: information about GRF, used in the game and (part of it) in savegames.
    #[derive(Debug)]
    "GRFConfig" ["newgrf_config"] => pub struct GRFConfig {
        /// grfid and md5sum to uniquely identify newgrfs
        pub ident: GRFIdentifier,
        /// MD5 checksum of original file if only a 'compatible' file was loaded
        pub original_md5sum: MD5Hash => "MD5Hash",
        /// Filename - either with or without full path
        pub filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// NOSAVE: GRF name (Action 0x08)
        pub name: GRFTextWrapper => "GRFTextWrapper",
        /// NOSAVE: GRF info (author, copyright, ...) (Action 0x08)
        pub info: GRFTextWrapper => "GRFTextWrapper",
        /// NOSAVE: URL belonging to this GRF.
        pub url: GRFTextWrapper => "GRFTextWrapper",
        /// NOSAVE: Error/Warning during GRF loading (Action 0x0B)
        pub errors: NativeVec<GRFError> => "RustVector<GRFError>",
        /// NOSAVE: Version a `NewGRF` can set so only the newest `NewGRF` is shown
        pub version: u32,
        /// NOSAVE: Minimum compatible version a `NewGRF` can define
        pub min_loadable_version: u32,
        /// NOSAVE: `GCF_Flags`, bitset
        pub flags: GRFConfigFlags => "GRFConfigFlags",
        /// NOSAVE: `GRFStatus`, enum
        pub status: GRFStatus => "GRFStatus",
        /// NOSAVE: bugs in this GRF in this run, @see enum `GRFBugs`
        pub grf_bugs: GRFBugs => "GRFBugs",
        /// NOSAVE: Number of valid parameters (action 0x14)
        pub num_valid_params: u8,
        /// `GRFPalette`, bitset
        pub palette: u8,
        /// NOSAVE: did this newgrf specify any defaults for it's parameters
        pub has_param_defaults: bool,
        /// NOSAVE: extra information about the parameters
        pub param_info: NativeVec<OptionalGRFParameterInfo> => "RustVector<OptionalGRFParameterInfo>",
        /// GRF parameters
        pub param: NativeVec<u32> => "RustVector<uint32_t>",
    }
}

/// `GRFConfigList`, a vector of owned configs: each element is a config Rust allocated with
/// [`new_config`], which the list frees when it drops the element.
pub type GRFConfigList = NativeVec<*mut GRFConfig>;

impl GRFIdentifier {
    /// `GRFIdentifier{}`.
    pub(crate) const fn new() -> Self {
        Self {
            grfid: 0,
            md5sum: [0; crate::md5::MD5_HASH_BYTES],
        }
    }

    /// Does the identification match the provided values? `md5sum` may be `None`, in which
    /// case it is not checked.
    #[must_use]
    pub(crate) fn has_grf_identifier(&self, grfid: u32, md5sum: Option<&MD5Hash>) -> bool {
        if self.grfid != grfid {
            return false;
        }
        let Some(md5sum) = md5sum else {
            return true;
        };
        *md5sum == self.md5sum
    }
}

impl GRFError {
    /// `GRFError(severity, nfo_line, message)`.
    #[must_use]
    pub(crate) const fn new(severity: StringID, nfo_line: u32, message: StringID) -> Self {
        Self {
            custom_message: NativeVec::new(),
            data: NativeVec::new(),
            message,
            severity,
            nfo_line,
            param_value: [0; 2],
        }
    }
}

/// `config->errors.emplace_back(severity, nfo_line, message)`: the new error, live until the
/// config's errors next change.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
pub(crate) fn emplace_error(
    config: *mut GRFConfig,
    severity: StringID,
    nfo_line: u32,
    message: StringID,
) -> *mut GRFError {
    // SAFETY: The module's contract; the borrow makes no call.
    let errors = unsafe { &mut (*config).errors };
    errors.push(GRFError::new(severity, nfo_line, message));
    errors.as_mut_ptr().wrapping_add(errors.len() - 1)
}

/// `std::ranges::find(config->errors, nfo_line, &GRFError::nfo_line)`, or, when there is none,
/// [`emplace_error`]: the error, live until the config's errors next change.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
pub(crate) fn find_or_emplace_error(
    config: *mut GRFConfig,
    severity: StringID,
    nfo_line: u32,
    message: StringID,
) -> *mut GRFError {
    // SAFETY: The module's contract; the borrow ends with the search.
    let errors = unsafe { &mut (*config).errors };
    if let Some(index) = errors.iter().position(|error| error.nfo_line == nfo_line) {
        return errors.as_mut_ptr().wrapping_add(index);
    }
    emplace_error(config, severity, nfo_line, message)
}

/// `error->data = data`, for an error [`find_or_emplace_error`] or `DisableGrf` returned,
/// which is live until its config's errors next change.
#[expect(unsafe_code, reason = "a live error (the module's contract)")]
pub(crate) fn set_error_data(error: *mut GRFError, data: &[u8]) {
    // SAFETY: The module's contract; the borrow makes no call.
    unsafe { (*error).data.edit(|text| data.clone_into(text)) };
}

/// `error->param_value[index] = value`, for an error as [`set_error_data`] takes.
#[expect(unsafe_code, reason = "a live error (the module's contract)")]
pub(crate) fn set_error_param_value(error: *mut GRFError, index: usize, value: u32) {
    // SAFETY: The module's contract.
    unsafe { (*error).param_value[index] = value };
}

impl GRFParameterInfo {
    /// `GRFParameterInfo(nr)`: create a new empty `GRFParameterInfo` object, for the newgrf
    /// parameter `nr` that is changed.
    #[must_use]
    pub(crate) const fn new(nr: u8) -> Self {
        Self {
            name: GRFTextList::new(),
            desc: GRFTextList::new(),
            min_value: 0,
            max_value: u32::MAX,
            def_value: 0,
            r#type: GRFParameterType::PTYPE_UINT_ENUM,
            param_nr: nr,
            first_bit: 0,
            num_bit: 32,
            complete_labels: false,
            value_names: NativeVec::new(),
        }
    }

    /// `Finalize`: finalize Action 14 info after file scan is finished.
    pub(crate) fn finalize(&mut self) {
        let (min_value, max_value) = (self.min_value, self.max_value);
        // Remove value names outside of the permitted range of values.
        self.value_names
            .edit(|names| names.retain(|vn| !(vn.first < min_value || vn.first > max_value)));

        // Test if the number of named values matches the full ranges of values. -1 because the
        // range is inclusive. The left side is a 32-bit difference and the right side a
        // `size_t`, which wraps when there are no names.
        let labels = self.value_names.len().wrapping_sub(1);
        self.complete_labels =
            usize::try_from(max_value.wrapping_sub(min_value)).is_ok_and(|range| range == labels);
    }
}

impl OptionalGRFParameterInfo {
    /// An empty `std::optional<GRFParameterInfo>`.
    #[must_use]
    pub(crate) const fn none() -> Self {
        Self {
            has_value: false,
            value: GRFParameterInfo::new(0),
        }
    }
}

impl GRFConfig {
    /// `GRFConfig::MAX_NUM_PARAMS`.
    pub const MAX_NUM_PARAMS: u8 = 0x80;

    /// `GRFConfig(filename)`: every other member at its default.
    #[must_use]
    pub(crate) const fn new(filename: NativeVec<u8>) -> Self {
        Self {
            ident: GRFIdentifier {
                grfid: 0,
                md5sum: [0; crate::md5::MD5_HASH_BYTES],
            },
            original_md5sum: [0; crate::md5::MD5_HASH_BYTES],
            filename,
            name: GRFTextWrapper::new(),
            info: GRFTextWrapper::new(),
            url: GRFTextWrapper::new(),
            errors: NativeVec::new(),
            version: 0,
            min_loadable_version: 0,
            flags: GRFConfigFlags::EMPTY,
            status: GRFStatus::GCS_UNKNOWN,
            grf_bugs: GRFBugs::EMPTY,
            num_valid_params: Self::MAX_NUM_PARAMS,
            palette: 0,
            has_param_defaults: false,
            param_info: NativeVec::new(),
            param: NativeVec::new(),
        }
    }

    /// `IsCompatible`: return whether this `NewGRF` can replace an older version of the same
    /// `NewGRF`.
    #[must_use]
    pub(crate) const fn is_compatible(&self, old_version: u32) -> bool {
        self.min_loadable_version <= old_version && old_version <= self.version
    }

    /// `SetParams`: assign the parameters.
    pub(crate) fn set_params(&mut self, pars: &[u32]) {
        self.param.edit(|param| {
            param.clear();
            param.extend_from_slice(pars);
        });
    }

    /// `CopyParams`: copy the parameter information from the `src` config.
    pub(crate) fn copy_params(&mut self, src: &Self) {
        self.param.clone_from(&src.param);
    }

    /// `GetName`: get the name of this grf. In case the name isn't known the filename is
    /// returned. A raw span, as the original's `std::string`'s view: live until the name's
    /// shared list or the filename next changes, or their storage is destroyed.
    #[must_use]
    pub fn get_name(&self) -> ByteSpan {
        match get_grf_string_from_grf_text_wrapper(&self.name) {
            Some(name) if name.size != 0 => name,
            _ => ByteSpan::of(&self.filename),
        }
    }

    /// `GetTextfile`: search a textfile file next to this `NewGRF`. `r#type` is the type of the
    /// textfile to search for. Returns the filename for the textfile.
    #[must_use]
    pub fn get_textfile(&self, r#type: TextfileType) -> Option<Vec<u8>> {
        get_textfile(r#type, Subdirectory::NEWGRF_DIR, &self.filename)
    }

    /// `GetValue`: get the value of the given user-changeable parameter.
    #[must_use]
    pub(crate) fn get_value(&self, info: &GRFParameterInfo) -> u32 {
        // If the parameter is not set then it must be 0.
        if usize::from(info.param_nr) >= self.param.len() {
            return 0;
        }

        // GB doesn't work correctly with nbits == 32, so handle that case here.
        if info.num_bit == 32 {
            return self.param[usize::from(info.param_nr)];
        }

        gb(
            self.param[usize::from(info.param_nr)],
            info.first_bit,
            info.num_bit,
        )
    }

    /// `SetSuitablePalette`: set the palette of this `GRFConfig` to something suitable. That is
    /// either the setting coming from the `NewGRF` or the globally used palette.
    pub(crate) fn set_suitable_palette(&mut self) {
        let pal = match GRFPalette(self.palette & GRFPalette::GRFP_GRF_MASK.0) {
            GRFPalette::GRFP_GRF_DOS => crate::gfx_type::PaletteType::PAL_DOS,
            GRFPalette::GRFP_GRF_WINDOWS => crate::gfx_type::PaletteType::PAL_WINDOWS,
            _ => {
                if settings_client().gui.newgrf_default_palette.get() == 1 {
                    crate::gfx_type::PaletteType::PAL_WINDOWS
                } else {
                    crate::gfx_type::PaletteType::PAL_DOS
                }
            }
        };
        sb_u8(
            &mut self.palette,
            GRFPalette::GRFP_USE_BIT.0,
            1,
            if pal == crate::gfx_type::PaletteType::PAL_WINDOWS {
                GRFPalette::GRFP_USE_WINDOWS.0
            } else {
                GRFPalette::GRFP_USE_DOS.0
            },
        );
    }

    /// `FinalizeParameterInfo`: finalize Action 14 info after file scan is finished.
    pub(crate) fn finalize_parameter_info(&mut self) {
        for info in &mut self.param_info {
            if !info.has_value {
                continue;
            }
            info.value.finalize();
        }
    }
}

impl Clone for GRFConfig {
    /// `GRFConfig(const GRFConfig &config)`: create a new `GRFConfig` that is a deep copy of an
    /// existing config. The text lists are shared, as the original's `shared_ptr`s are.
    fn clone(&self) -> Self {
        let mut config = Self {
            ident: self.ident,
            original_md5sum: self.original_md5sum,
            filename: self.filename.clone(),
            name: self.name.clone(),
            info: self.info.clone(),
            url: self.url.clone(),
            errors: self.errors.clone(),
            version: self.version,
            min_loadable_version: self.min_loadable_version,
            flags: self.flags,
            status: self.status,
            grf_bugs: self.grf_bugs,
            num_valid_params: self.num_valid_params,
            palette: self.palette,
            has_param_defaults: self.has_param_defaults,
            param_info: self.param_info.clone(),
            param: self.param.clone(),
        };
        config.flags.reset(GRFConfigFlag::Copy);
        config
    }
}

/// `std::make_unique<GRFConfig>(config)`: a config the caller owns, freed by
/// [`delete_config`] or by the list that takes it.
pub(crate) fn new_config(config: GRFConfig) -> *mut GRFConfig {
    #[cfg(test)]
    tests::LIVE_CONFIGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Box::into_raw(Box::new(config))
}

/// The destruction of a config from [`new_config`].
#[expect(
    unsafe_code,
    reason = "a config the caller owns (the module's contract)"
)]
pub(crate) fn delete_config(config: *mut GRFConfig) {
    #[cfg(test)]
    tests::LIVE_CONFIGS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: The module's contract: the config came from `new_config` and its owner gives it
    // up here.
    drop(unsafe { Box::from_raw(config) });
}

/// `SetValue`: set the value of the given user-changeable parameter. `info` may name an
/// element of the config's own `param_info`, so both are reached through raw pointers.
#[expect(
    unsafe_code,
    reason = "a live config and a live parameter info (the module's contract)"
)]
pub(crate) fn set_value(config: *mut GRFConfig, info: *const GRFParameterInfo, value: u32) {
    // SAFETY: The module's contract: both are live; each read ends with its statement and no
    // reference spans a write.
    let (min_value, max_value, param_nr, first_bit, num_bit) = unsafe {
        (
            (*info).min_value,
            (*info).max_value,
            usize::from((*info).param_nr),
            (*info).first_bit,
            (*info).num_bit,
        )
    };
    let value = crate::math::clamp(value, min_value, max_value);

    {
        // SAFETY: As above: the parameters are not the info, and the borrow ends before the
        // window call.
        let param = unsafe { &mut (*config).param };
        // Allocate the new parameter if it's not already present.
        if param_nr >= param.len() {
            param.resize(param_nr + 1, 0);
        }

        // SB doesn't work correctly with nbits == 32, so handle that case here.
        if num_bit == 32 {
            param[param_nr] = value;
        } else {
            sb(&mut param[param_nr], first_bit, num_bit, value);
        }
    }

    crate::window_func::set_window_dirty(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
    );
}

/// `SetParameterDefaults`: set the default value for all parameters as specified by
/// action14.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
pub(crate) fn set_parameter_defaults(config: *mut GRFConfig) {
    // SAFETY: The module's contract; each borrow ends with its statement.
    unsafe { (*config).param.clear() };

    // SAFETY: As above.
    if !unsafe { (*config).has_param_defaults } {
        return;
    }

    let mut index = 0;
    // SAFETY: As above; `set_value` changes only `param`, so the info stays in place.
    while index < unsafe { (*config).param_info.len() } {
        // SAFETY: As above.
        let info = unsafe { (*config).param_info.as_mut_ptr().add(index) };
        // SAFETY: As above: the element is live, and its address is taken without a borrow.
        if unsafe { (*info).has_value } {
            // SAFETY: The module's contract; the access ends with its statement.
            let info = unsafe { &raw const (*info).value };
            // SAFETY: As above.
            set_value(config, info, unsafe { (*info).def_value });
        }
        index += 1;
    }
}

/// `_all_grfs`: first item in list of all scanned `NewGRFs`.
static ALL_GRFS: GameState<GRFConfigList> = GameState::new(NativeVec::new());
/// `_grfconfig`: first item in list of current GRF set up.
static GRFCONFIG: GameState<GRFConfigList> = GameState::new(NativeVec::new());
/// `_grfconfig_newgame`: first item in list of default GRF set up.
static GRFCONFIG_NEWGAME: GameState<GRFConfigList> = GameState::new(NativeVec::new());
/// `_grfconfig_static`: first item in list of static GRF set up.
static GRFCONFIG_STATIC: GameState<GRFConfigList> = GameState::new(NativeVec::new());

/// `&_grfconfig`.
#[must_use]
pub fn grfconfig() -> *mut GRFConfigList {
    GRFCONFIG.get()
}

/// `&_grfconfig_newgame`.
pub(crate) fn grfconfig_newgame() -> *mut GRFConfigList {
    GRFCONFIG_NEWGAME.get()
}

/// `&_grfconfig_static`.
pub(crate) fn grfconfig_static() -> *mut GRFConfigList {
    GRFCONFIG_STATIC.get()
}

/// The number of configs in a live list.
#[expect(unsafe_code, reason = "a live list (the module's contract)")]
pub(crate) fn list_len(list: *const GRFConfigList) -> usize {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (*list).len() }
}

/// The config at `index` of a live list, which the caller keeps below its length.
#[expect(unsafe_code, reason = "a live list (the module's contract)")]
pub(crate) fn list_at(list: *const GRFConfigList, index: usize) -> *mut GRFConfig {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (&*list)[index] }
}

/// Edit a live list's vector, which no other borrow reaches meanwhile.
#[expect(unsafe_code, reason = "a live list (the module's contract)")]
fn edit_list<R>(list: *mut GRFConfigList, edit: impl FnOnce(&mut Vec<*mut GRFConfig>) -> R) -> R {
    // SAFETY: The module's contract: the list is live, and the edit makes no call that reaches
    // it.
    unsafe { (*list).edit(edit) }
}

/// `UpdateNewGRFConfigPalette`: update the palettes of the graphics from the config file.
/// Called when changing the default palette in advanced settings.
#[expect(
    unsafe_code,
    reason = "the configs of the three lists (the module's contract)"
)]
pub(crate) fn update_newgrf_config_palette() {
    for list in [
        GRFCONFIG_NEWGAME.get(),
        GRFCONFIG_STATIC.get(),
        ALL_GRFS.get(),
    ] {
        for index in 0..list_len(list) {
            // SAFETY: The module's contract; the borrow makes no call into C++.
            unsafe { &mut *list_at(list, index) }.set_suitable_palette();
        }
    }
}

/// `ClearGRFConfigList`: clear a GRF Config list, freeing all nodes. The list keeps its
/// buffer, as `std::vector::clear` does.
pub(crate) fn clear_grf_config_list(config: *mut GRFConfigList) {
    edit_list(config, |configs| {
        for config in configs.drain(..) {
            delete_config(config);
        }
    });
}

/// `AppendGRFConfigList`: append a GRF Config list onto another list; the copied GRF will be
/// processed up to `GLS_INIT` when `init_only`.
#[expect(
    unsafe_code,
    reason = "the configs of live lists (the module's contract)"
)]
fn append_grf_config_list(dst: *mut GRFConfigList, src: *const GRFConfigList, init_only: bool) {
    let mut index = 0;
    while index < list_len(src) {
        // SAFETY: The module's contract; the borrow ends with the copy.
        let mut c = unsafe { &*list_at(src, index) }.clone();
        c.flags.set_to(GRFConfigFlag::InitOnly, init_only);
        let c = new_config(c);
        edit_list(dst, |dst| dst.push(c));
        index += 1;
    }
}

/// `CopyGRFConfigList`: copy a GRF Config list; the copied GRF will be processed up to
/// `GLS_INIT` when `init_only`.
pub(crate) fn copy_grf_config_list(
    dst: *mut GRFConfigList,
    src: *const GRFConfigList,
    init_only: bool,
) {
    // Clear destination as it will be overwritten
    clear_grf_config_list(dst);
    append_grf_config_list(dst, src, init_only);
}

/// `dst = std::move(src)` of two distinct live lists: `dst`'s configs and buffer are freed, `dst`
/// takes `src`'s buffer and `src` is left empty.
#[expect(unsafe_code, reason = "two live lists (the module's contract)")]
pub(crate) fn move_grf_config_list(dst: *mut GRFConfigList, src: *mut GRFConfigList) {
    clear_grf_config_list(dst);
    // SAFETY: This function's contract; the two borrows are of distinct lists.
    unsafe { *dst = std::mem::take(&mut *src) };
}

/// `RemoveDuplicatesFromGRFConfigList`: removes duplicates from lists of `GRFConfigs`. These
/// duplicates are introduced when the `_grfconfig_static` GRFs are appended to the
/// `_grfconfig` on a newgame or savegame. As the parameters of the static GRFs could be
/// different that the parameters of the ones used non-statically. This can result in desyncs
/// in multiplayers, so the duplicate static GRFs have to be removed.
///
/// This function _assumes_ that all static GRFs are placed after the non-static GRFs.
#[expect(
    unsafe_code,
    reason = "the configs of a live list (the module's contract)"
)]
fn remove_duplicates_from_grf_config_list(list: *mut GRFConfigList) {
    edit_list(list, |list| {
        if list.is_empty() {
            return;
        }

        let mut it = 0;
        while it < list.len() {
            // SAFETY: The module's contract: each element is a live config.
            let grfid = unsafe { (*list[it]).ident.grfid };
            let mut kept = it + 1;
            for next in it + 1..list.len() {
                let c = list[next];
                // SAFETY: As above.
                if grfid == unsafe { (*c).ident.grfid } {
                    delete_config(c);
                } else {
                    list[kept] = c;
                    kept += 1;
                }
            }
            list.truncate(kept);
            it += 1;
        }
    });
}

/// `AppendStaticGRFConfigs`: appends the static GRFs to a list of GRFs.
pub(crate) fn append_static_grf_configs(dst: *mut GRFConfigList) {
    append_grf_config_list(dst, GRFCONFIG_STATIC.get(), false);
    remove_duplicates_from_grf_config_list(dst);
}

/// `AppendToGRFConfigList`: appends an element to a list of GRFs, which takes it.
pub(crate) fn append_to_grf_config_list(dst: *mut GRFConfigList, el: *mut GRFConfig) {
    edit_list(dst, |dst| dst.push(el));
    remove_duplicates_from_grf_config_list(dst);
}

/// `ResetGRFConfig`: reset the current GRF Config to either blank or newgame settings.
pub(crate) fn reset_grf_config(defaults: bool) {
    copy_grf_config_list(GRFCONFIG.get(), GRFCONFIG_NEWGAME.get(), !defaults);
    append_static_grf_configs(GRFCONFIG.get());
}

/// `FormatArrayAsHex` of a checksum.
pub(crate) fn format_md5sum(md5sum: &MD5Hash) -> [u8; 2 * crate::md5::MD5_HASH_BYTES] {
    let mut hex = [0; 2 * crate::md5::MD5_HASH_BYTES];
    crate::byte_strings::format_array_as_hex(md5sum, &mut hex);
    hex
}

/// `IsGoodGRFConfigList`: check if all GRFs in the GRF config from a savegame can be loaded.
/// Returns `GLC_ALL_GOOD` when no problems occurred, all GRF files were found and loaded;
/// `GLC_COMPATIBLE` when for one or more GRF's no exact match was found, but a compatible GRF
/// with the same grfid was found and used instead; `GLC_NOT_FOUND` when for one or more GRF's
/// no match was found at all.
#[expect(
    unsafe_code,
    reason = "the configs of live lists (the module's contract)"
)]
pub(crate) fn is_good_grf_config_list(grfconfig: *mut GRFConfigList) -> GRFListCompatibility {
    let mut res = GRFListCompatibility::GLC_ALL_GOOD;

    for index in 0..list_len(grfconfig) {
        // SAFETY: The module's contract: the list's config and the scanned configs are live and
        // distinct, the list is not `_all_grfs`, and nothing here calls into C++ but the
        // debug output.
        let c = unsafe { &mut *list_at(grfconfig, index) };
        let mut f = find_grf_config(
            c.ident.grfid,
            FindGRFConfigMode::FGCM_EXACT,
            Some(&c.ident.md5sum),
            0,
        );
        // SAFETY: As above.
        if f.is_null() || unsafe { (*f).flags.test(GRFConfigFlag::Invalid) } {
            // If we have not found the exactly matching GRF try to find one with the same
            // grfid, as it most likely is compatible
            f = find_grf_config(
                c.ident.grfid,
                FindGRFConfigMode::FGCM_COMPATIBLE,
                None,
                c.version,
            );
            if f.is_null() {
                // No compatible grf was found, mark it as disabled
                debug!(
                    grf,
                    0,
                    "NewGRF {:08X} ({}) not found; checksum {}",
                    c.ident.grfid.swap_bytes(),
                    Bytes(&c.filename),
                    Bytes(&format_md5sum(&c.ident.md5sum))
                );

                c.status = GRFStatus::GCS_NOT_FOUND;
                res = GRFListCompatibility::GLC_NOT_FOUND;
                continue;
            }
            debug!(
                grf,
                1,
                "NewGRF {:08X} ({}) not found; checksum {}. Compatibility mode on",
                c.ident.grfid.swap_bytes(),
                Bytes(&c.filename),
                Bytes(&format_md5sum(&c.ident.md5sum))
            );
            if !c.flags.test(GRFConfigFlag::Compatible) {
                // Preserve original_md5sum after it has been assigned
                c.flags.set(GRFConfigFlag::Compatible);
                c.original_md5sum = c.ident.md5sum;
            }

            // Non-found has precedence over compatibility load
            if res != GRFListCompatibility::GLC_NOT_FOUND {
                res = GRFListCompatibility::GLC_COMPATIBLE;
            }
        }

        // compatible_grf:
        // SAFETY: As above: `f` is a live scanned config, distinct from `c`.
        let f = unsafe { &*f };
        debug!(
            grf,
            1,
            "Loading GRF {:08X} from {}",
            f.ident.grfid.swap_bytes(),
            Bytes(&f.filename)
        );
        // The filename could be the filename as in the savegame. As we need to load the GRF
        // here, we need the correct filename, so overwrite that in any case and set the name
        // and info when it is not set already. When the GRFConfigFlag::Copy flag is set, it is
        // certain that the filename is already a local one, so there is no need to replace it.
        if !c.flags.test(GRFConfigFlag::Copy) {
            c.filename.clone_from(&f.filename);
            c.ident.md5sum = f.ident.md5sum;
            c.name.assign(&f.name);
            c.info.assign(&f.name);
            c.errors.clear();
            c.version = f.version;
            c.min_loadable_version = f.min_loadable_version;
            c.num_valid_params = f.num_valid_params;
            c.param_info.clone_from(&f.param_info);
            c.has_param_defaults = f.has_param_defaults;
        }
    }

    res
}

/// `FindGRFConfig`: find a `NewGRF` in the scanned list, restricted by `mode`, with the
/// expected MD5 sum and the requested version. Returns the matching grf, if it exists in
/// `_all_grfs`, else null.
#[expect(unsafe_code, reason = "the scanned configs (the module's contract)")]
pub(crate) fn find_grf_config(
    grfid: u32,
    mode: FindGRFConfigMode,
    md5sum: Option<&MD5Hash>,
    desired_version: u32,
) -> *const GRFConfig {
    native_assert!((mode == FindGRFConfigMode::FGCM_EXACT) != md5sum.is_none());
    let mut best: *const GRFConfig = std::ptr::null();
    for index in 0..list_len(ALL_GRFS.get()) {
        let ptr = list_at(ALL_GRFS.get(), index);
        // SAFETY: The module's contract; the borrow makes no call.
        let c = unsafe { &*ptr };
        // if md5sum is set, we look for an exact match and continue if not found
        if !c.ident.has_grf_identifier(grfid, md5sum) {
            continue;
        }
        // return it, if the exact same newgrf is found, or if we do not care about finding
        // "the best"
        if md5sum.is_some() || mode == FindGRFConfigMode::FGCM_ANY {
            return ptr;
        }
        // Skip incompatible stuff, unless explicitly allowed
        if mode != FindGRFConfigMode::FGCM_NEWEST && c.flags.test(GRFConfigFlag::Invalid) {
            continue;
        }
        // check version compatibility
        if mode == FindGRFConfigMode::FGCM_COMPATIBLE && !c.is_compatible(desired_version) {
            continue;
        }
        // remember the newest one as "the best"
        // SAFETY: As above: `best` is an earlier live config.
        if best.is_null() || c.version > unsafe { (*best).version } {
            best = ptr;
        }
    }

    best
}

/// `GetName(*GetGRFConfig(grfid))`: the name of a `NewGRF` of the current config, or none if the
/// config does not have it.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
#[must_use]
pub fn get_grf_config_name(grfid: u32) -> Option<Vec<u8>> {
    // SAFETY: The module's contract; the borrow ends with the copy of the name.
    let config = unsafe { get_grf_config(grfid, u32::MAX).as_ref() }?;
    // SAFETY: As above.
    Some(unsafe { config.get_name().bytes() }.to_vec())
}

/// `GetGRFConfig`: retrieve a `NewGRF` from the current config by its grfid, with a GRFID
/// mask to allow for partial matching. Returns the grf config, if it exists, else null.
#[expect(unsafe_code, reason = "the current configs (the module's contract)")]
pub(crate) fn get_grf_config(grfid: u32, mask: u32) -> *mut GRFConfig {
    for index in 0..list_len(GRFCONFIG.get()) {
        let c = list_at(GRFCONFIG.get(), index);
        // SAFETY: The module's contract; the read ends with the statement.
        if (unsafe { (*c).ident.grfid } & mask) == (grfid & mask) {
            return c;
        }
    }

    std::ptr::null_mut()
}

/// `GRFGetSizeOfDataSection`: get the data section size of a GRF, or `SIZE_MAX` if the file has
/// no separate data section.
pub(crate) fn grf_get_size_of_data_section(f: &mut FileHandle) -> usize {
    const HEADER_LEN: usize = 14;

    let mut data = [0; HEADER_LEN];
    if f.read(&mut data) == HEADER_LEN
        // The signature stands behind the two zero bytes no version 1 file starts with.
        && let Some(&offset) = data
            .strip_prefix(&[0; 2])
            .and_then(|data| data.strip_prefix(&GRF_CONT_V2_SIG))
            .and_then(<[u8]>::as_array)
    {
        // Valid container version 2, get data section size.
        let offset = u32::from_le_bytes(offset) as usize;
        if offset >= 1024 * 1024 * 1024 {
            debug!(grf, 0, "Unexpectedly large offset for NewGRF");
            // Having more than 1 GiB of data is very implausible. Mostly because then
            // all pools in OpenTTD are flooded already. Or it's just Action C all over.
            // In any case, the offsets to graphics will likely not work either.
            return usize::MAX;
        }
        return HEADER_LEN + offset;
    }

    usize::MAX
}

/// `CalcGRFMD5Sum`: calculate the MD5 sum for a GRF, and store it in the config. `subdir` is the
/// subdirectory to look in. Returns whether the MD5 sum was successfully computed.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
fn calc_grf_md5sum(config: *mut GRFConfig, subdir: Subdirectory) -> bool {
    let mut size = 0;

    // open the file
    // SAFETY: The module's contract; the borrow ends with the call, which reads no config.
    let filename = unsafe { &(*config).filename };
    let Some(mut f) = fio_fopen_file(filename, b"rb", subdir, Some(&mut size)) else {
        return false;
    };

    let start = f.tell();
    size = size.min(grf_get_size_of_data_section(&mut f));

    if start < 0 || f.seek(position_to_size(start), SEEK_SET) < 0 {
        return false;
    }

    // calculate md5sum
    // SAFETY: As above.
    unsafe { (*config).ident.md5sum = md5_of_file(&mut f, size) };

    true
}

/// `FillGRFDetails`: find the GRFID of a given grf, and calculate its md5sum. `is_static`
/// when the grf is static; `subdir` is the subdirectory to search in. Returns whether the
/// operation was successfully completed.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
pub(crate) fn fill_grf_details(
    s: &crate::newgrf_loading::Services,
    config: *mut GRFConfig,
    is_static: bool,
    subdir: Subdirectory,
) -> bool {
    // SAFETY: The module's contract; the borrow ends with the call, which reads no config.
    if !fio_check_file_exists(unsafe { &(*config).filename }, subdir) {
        // SAFETY: As above.
        unsafe { (*config).status = GRFStatus::GCS_NOT_FOUND };
        return false;
    }

    // Find and load the Action 8 information
    crate::newgrf_loading::load_new_grf_file(
        s,
        config,
        GrfLoadingStage::GLS_FILESCAN,
        subdir,
        true,
    );
    {
        // SAFETY: As above; the borrow makes no call into C++.
        let config = unsafe { &mut *config };
        config.set_suitable_palette();
        config.finalize_parameter_info();

        // Skip if the grfid is 0 (not read) or if it is an internal GRF
        if config.ident.grfid == 0 || config.flags.test(GRFConfigFlag::System) {
            return false;
        }
    }

    if is_static {
        // Perform a 'safety scan' for static GRFs
        crate::newgrf_loading::load_new_grf_file(
            s,
            config,
            GrfLoadingStage::GLS_SAFETYSCAN,
            subdir,
            true,
        );

        // GRFConfigFlag::Unsafe is set if GLS_SAFETYSCAN finds unsafe actions
        // SAFETY: As above.
        if unsafe { (*config).flags.test(GRFConfigFlag::Unsafe) } {
            return false;
        }
    }

    calc_grf_md5sum(config, subdir)
}

/// `GRFFileScanner::AddFile`: scan one file found by the scanner and add its config to
/// `_all_grfs` unless the same GRF is there already; `num_scanned` counts it either way.
/// Returns whether the config was added.
fn add_file(s: &crate::newgrf_loading::Services, filename: &[u8], num_scanned: &mut u32) -> bool {
    // Abort if the user stopped the game during a scan.
    if crate::openttd::exit_game() {
        return false;
    }

    let mut added = false;
    let grfconfig = new_config(GRFConfig::new(NativeVec::from_vec(filename.to_vec())));
    if fill_grf_details(s, grfconfig, false, Subdirectory::NEWGRF_DIR) {
        // SAFETY-free: the configs are read through their raw pointers in `same_grf`.
        let duplicate = (0..list_len(ALL_GRFS.get()))
            .any(|index| same_grf(grfconfig, list_at(ALL_GRFS.get(), index)));
        if !duplicate {
            edit_list(ALL_GRFS.get(), |all| all.push(grfconfig));
            added = true;
        }
    }

    *num_scanned += 1;

    s.update_newgrf_scan_status(*num_scanned, grfconfig);
    s.game_loop_pause();

    if !added {
        delete_config(grfconfig);
    }
    added
}

/// `c->ident.grfid == gc->ident.grfid && c->ident.md5sum == gc->ident.md5sum`.
#[expect(unsafe_code, reason = "two live configs (the module's contract)")]
fn same_grf(c: *const GRFConfig, gc: *const GRFConfig) -> bool {
    // SAFETY: The module's contract; the reads end with the statement.
    unsafe { (*c).ident.grfid == (*gc).ident.grfid && (*c).ident.md5sum == (*gc).ident.md5sum }
}

/// The config of a live list `position`, which the list takes, inserted before the element at
/// `position`.
pub(crate) fn insert_grf_config(list: *mut GRFConfigList, position: usize, config: *mut GRFConfig) {
    edit_list(list, |list| list.insert(position, config));
}

/// `list.erase(list.begin() + first, list.begin() + end)`: the erased configs are freed.
pub(crate) fn erase_grf_configs(list: *mut GRFConfigList, first: usize, end: usize) {
    edit_list(list, |list| {
        for config in list.drain(first..end) {
            delete_config(config);
        }
    });
}

/// `GRFBuildParamList`: build a string containing space separated parameter values.
pub(crate) fn grf_build_param_list(c: &GRFConfig) -> String {
    let values: Vec<_> = c.param.iter().map(u32::to_string).collect();
    values.join(" ")
}

/* Exports for the C++ facades of newgrf_config.h. */

/// `std::make_unique<GRFConfig>(filename)`.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_grf_config_new(filename: ByteSpan) -> *mut GRFConfig {
    // SAFETY: This function's contract.
    let filename = unsafe { filename.bytes() }.to_vec();
    new_config(GRFConfig::new(NativeVec::from_vec(filename)))
}

/// `std::make_unique<GRFConfig>(config)`: the copy constructor.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_clone(config: *const GRFConfig) -> *mut GRFConfig {
    // SAFETY: This function's contract.
    new_config(unsafe { &*config }.clone())
}

/// `delete config`, for `GRFConfigPtr`'s deleter.
///
/// # Safety
/// `config` came from one of these exports and its owner gives it up.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export taking the caller's owned config")]
pub unsafe extern "C" fn openttd_rust_grf_config_delete(config: *mut GRFConfig) {
    delete_config(config);
}

/// `GRFConfig::GetName`, borrowed from the config until it changes.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_name(config: *const GRFConfig) -> ByteSpan {
    // SAFETY: This function's contract.
    unsafe { &*config }.get_name()
}

/// Whether [`GRFConfig::get_textfile`] finds one.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_has_textfile(
    config: *const GRFConfig,
    r#type: TextfileType,
) -> u8 {
    // SAFETY: This function's contract.
    unsafe { &*config }.get_textfile(r#type).is_some().into()
}

/// `GRFConfig::CopyParams`.
///
/// # Safety
/// `config` and `src` name live, distinct configs.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live configs")]
pub unsafe extern "C" fn openttd_rust_grf_config_copy_params(
    config: *mut GRFConfig,
    src: *const GRFConfig,
) {
    // SAFETY: This function's contract.
    unsafe { &mut *config }.copy_params(unsafe { &*src });
}

/// `GRFConfig::IsCompatible`.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_is_compatible(
    config: *const GRFConfig,
    old_version: u32,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(unsafe { &*config }.is_compatible(old_version))
}

/// `GRFConfig::GetValue`.
///
/// # Safety
/// `config` and `info` name live records.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live records")]
pub unsafe extern "C" fn openttd_rust_grf_config_get_value(
    config: *const GRFConfig,
    info: *const GRFParameterInfo,
) -> u32 {
    // SAFETY: This function's contract; both are only read.
    unsafe { &*config }.get_value(unsafe { &*info })
}

/// `GRFConfig::SetValue`.
///
/// # Safety
/// `config` and `info` name live records.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live records")]
pub unsafe extern "C" fn openttd_rust_grf_config_set_value(
    config: *mut GRFConfig,
    info: *const GRFParameterInfo,
    value: u32,
) {
    set_value(config, info, value);
}

/// `GRFConfig::SetParameterDefaults`.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_set_parameter_defaults(config: *mut GRFConfig) {
    set_parameter_defaults(config);
}

/// `GRFConfig::param.emplace_back(0)`, for the parameter window.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_param_push_zero(config: *mut GRFConfig) {
    // SAFETY: This function's contract.
    unsafe { &mut *config }.param.push(0);
}

/// `GRFConfig::param.pop_back()`, for the parameter window, which never pops an empty vector.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_grf_config_param_pop(config: *mut GRFConfig) {
    // SAFETY: This function's contract.
    unsafe { &mut *config }.param.pop();
}

/// `GRFParameterInfo(nr)` into the caller's storage, for the parameter window's dummy info,
/// whose lists stay empty and need no drop.
///
/// # Safety
/// `info` names writable storage for an info.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export writing the caller's storage")]
pub unsafe extern "C" fn openttd_rust_grf_parameter_info_init(info: *mut GRFParameterInfo, nr: u8) {
    // SAFETY: This function's contract.
    unsafe { info.write(GRFParameterInfo::new(nr)) };
}

/// `&_all_grfs`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export of the process-wide list's address")]
pub extern "C" fn openttd_rust_all_grfs() -> *mut GRFConfigList {
    ALL_GRFS.get()
}

/// `&_grfconfig`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export of the process-wide list's address")]
pub extern "C" fn openttd_rust_grfconfig() -> *mut GRFConfigList {
    GRFCONFIG.get()
}

/// `&_grfconfig_newgame`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export of the process-wide list's address")]
pub extern "C" fn openttd_rust_grfconfig_newgame() -> *mut GRFConfigList {
    GRFCONFIG_NEWGAME.get()
}

/// `&_grfconfig_static`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export of the process-wide list's address")]
pub extern "C" fn openttd_rust_grfconfig_static() -> *mut GRFConfigList {
    GRFCONFIG_STATIC.get()
}

/// `list.insert(list.begin() + position, std::move(config))`.
///
/// # Safety
/// `list` names a live list, `position` is at most its length, and `config` is an owned
/// config the list takes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_insert(
    list: *mut GRFConfigList,
    position: usize,
    config: *mut GRFConfig,
) {
    insert_grf_config(list, position, config);
}

/// `list[position] = std::move(config)`: the displaced config is freed.
///
/// # Safety
/// `list` names a live list, `position` is below its length, and `config` is an owned config
/// the list takes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_replace(
    list: *mut GRFConfigList,
    position: usize,
    config: *mut GRFConfig,
) {
    let old = edit_list(list, |list| std::mem::replace(&mut list[position], config));
    delete_config(old);
}

/// `list.erase(list.begin() + first, list.begin() + end)`: the erased configs are freed.
///
/// # Safety
/// `list` names a live list and `first <= end <=` its length.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_erase(
    list: *mut GRFConfigList,
    first: usize,
    end: usize,
) {
    erase_grf_configs(list, first, end);
}

/// `ClearGRFConfigList`.
///
/// # Safety
/// `list` names a live list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_clear(list: *mut GRFConfigList) {
    clear_grf_config_list(list);
}

/// [`move_grf_config_list`] for C++.
///
/// # Safety
/// `dst` and `src` name live, distinct lists.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live lists")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_move(
    dst: *mut GRFConfigList,
    src: *mut GRFConfigList,
) {
    move_grf_config_list(dst, src);
}

/// The destructor of a list C++ owns: its configs and buffer are freed, and the list is left
/// empty.
///
/// # Safety
/// `list` names a live list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_free(list: *mut GRFConfigList) {
    clear_grf_config_list(list);
    // SAFETY: This function's contract.
    drop(std::mem::take(unsafe { &mut *list }));
}

/// `CopyGRFConfigList`.
///
/// # Safety
/// `dst` and `src` name live lists.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live lists")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_copy(
    dst: *mut GRFConfigList,
    src: *const GRFConfigList,
    init_only: bool,
) {
    copy_grf_config_list(dst, src, init_only);
}

/// `AppendStaticGRFConfigs`.
///
/// # Safety
/// `dst` names a live list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_config_list_append_static(dst: *mut GRFConfigList) {
    append_static_grf_configs(dst);
}

/// `ResetGRFConfig`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_reset_grf_config(defaults: bool) {
    reset_grf_config(defaults);
}

/// `FindGRFConfig`; a null `md5sum` is none.
///
/// # Safety
/// A non-null `md5sum` names a live checksum.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live checksum")]
pub unsafe extern "C" fn openttd_rust_find_grf_config(
    grfid: u32,
    mode: FindGRFConfigMode,
    md5sum: *const MD5Hash,
    desired_version: u32,
) -> *const GRFConfig {
    // SAFETY: This function's contract.
    find_grf_config(grfid, mode, unsafe { md5sum.as_ref() }, desired_version)
}

/// `GetGRFConfig`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_grf_config(grfid: u32, mask: u32) -> *mut GRFConfig {
    get_grf_config(grfid, mask)
}

/// `FillGRFDetails`.
///
/// # Safety
/// `config` names a live config.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live config")]
pub unsafe extern "C" fn openttd_rust_fill_grf_details(
    s: &crate::newgrf_loading::Services,
    config: *mut GRFConfig,
    is_static: bool,
    subdir: Subdirectory,
) -> u8 {
    u8::from(fill_grf_details(s, config, is_static, subdir))
}

/// `GRFBuildParamList`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_build_param_list(
    c: &GRFConfig,
    sink: crate::news_func::Sink,
    target: *mut std::ffi::c_void,
) {
    let result = grf_build_param_list(c);
    sink(target, result.as_ptr(), result.len());
}

/// `_skip_all_newgrf_scanning`: set this flag to prevent any `NewGRF` scanning from being done, 1
/// for the next scan alone. The command line raises it.
static SKIP_ALL_NEWGRF_SCANNING: GameState<i32> = GameState::new(0);

/// `_skip_all_newgrf_scanning += 1`.
#[expect(unsafe_code, reason = "the serialized skip flag")]
pub(crate) fn skip_newgrf_scanning_once_more() {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { *SKIP_ALL_NEWGRF_SCANNING.get() += 1 };
}

/// `GRFFileScanner`: helper for scanning for files with GRF as extension.
struct GRFFileScanner<'a> {
    services: &'a crate::newgrf_loading::Services,
    /// The number of GRFs we have scanned.
    num_scanned: u32,
}

impl FileScanner for GRFFileScanner<'_> {
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        ControlFlow::Continue(add_file(
            self.services,
            &filename[basepath_length..],
            &mut self.num_scanned,
        ))
    }
}

impl GRFFileScanner<'_> {
    /// `DoScan`: do the scan for GRFs. Returns the number added. An entry whose status cannot be
    /// read ends the program, as the original's exception does, which the game loop lets pass.
    #[expect(unsafe_code, reason = "the serialized skip flag")]
    fn do_scan(services: &crate::newgrf_loading::Services) -> u32 {
        let skip = SKIP_ALL_NEWGRF_SCANNING.get();
        // SAFETY: The module's contract; one load and one store.
        unsafe {
            if *skip > 0 {
                if *skip == 1 {
                    *skip = 0;
                }
                return 0;
            }
        }

        let mut fs = GRFFileScanner {
            services,
            num_scanned: 0,
        };
        let mut scan = Scan {
            scanner: &mut fs,
            extension: b".grf",
        };
        let ret = match scan.scan(Subdirectory::NEWGRF_DIR, true, true) {
            Ok(num) => num,
            Err(end) => end.terminate(),
        };
        // The number scanned and the number returned may not be the same;
        // duplicate NewGRFs and base sets are ignored in the return value.
        let settings = settings_client();
        settings.gui.last_newgrf_count.set(fs.num_scanned);
        ret
    }
}

/// `GRFSorter`: simple sorter for GRFS. Returns true if the name of the first `NewGRF` is before
/// the name of the second.
#[expect(unsafe_code, reason = "two live configs (the module's contract)")]
fn grf_sorter(c1: *const GRFConfig, c2: *const GRFConfig) -> bool {
    // SAFETY: The module's contract; the names live during the comparison, which reads them only.
    let (name1, name2) = unsafe { ((*c1).get_name().bytes(), (*c2).get_name().bytes()) };
    crate::string_func::str_natural_compare(name1, name2, false) < 0
}

/// `ScanNewGRFFiles` and `DoScanNewGRFFiles`: scan for all `NewGRFs`. `on_scanned` is the call of
/// the callback, which there may be none of, after the scanning is complete: it returns false
/// where the callback raised an exception, and then so does this function, without the steps
/// that follow the call.
pub(crate) fn scan_newgrf_files(on_scanned: Option<impl FnOnce() -> bool>) -> bool {
    let grf = crate::gfxinit::grf_services();

    // First set the modal progress. This ensures that it will eventually let go of the paint
    // mutex.
    crate::progress::set_modal_progress(true);
    // Only then can we really start, especially by marking the whole screen dirty. Get those
    // other windows hidden!.
    mark_whole_screen_dirty();

    clear_grf_config_list(ALL_GRFS.get());
    tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::NewGRF));

    debug!(grf, 1, "Scanning for NewGRFs");
    let num = GRFFileScanner::do_scan(grf);

    debug!(grf, 1, "Scan complete, found {num} files");
    // The comparison reads the names alone, and no list.
    edit_list(ALL_GRFS.get(), |all| {
        crate::std_sort::sort(all, |&c1, &c2| grf_sorter(c1, c2));
    });
    crate::network_gamelist::network_after_newgrf_scan();

    // Yes... these are the NewGRF windows
    crate::window_func::invalidate_window_classes_data(WindowClass::WC_SAVELOAD, 0, true);
    crate::window_func::invalidate_window_data(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE),
        i32::from(GameOptionsInvalidationData::GOID_NEWGRF_RESCANNED.to_underlying()),
        true,
    );
    if !crate::openttd::exit_game()
        && let Some(on_scanned) = on_scanned
        && !on_scanned()
    {
        return false;
    }

    crate::window_func::close_window_by_class(WindowClass::WC_MODAL_PROGRESS, 0);
    crate::progress::set_modal_progress(false);
    mark_whole_screen_dirty();
    true
}

/// `ShowNewGRFSettings` (`newgrf_config.h`): open the window of the `NewGRF` settings, over the
/// configuration `config`, which it stores to if the player changes and applies it. It goes with
/// #1518.
pub fn show_newgrf_settings(
    editable: bool,
    show_params: bool,
    exec_changes: bool,
    config: *mut GRFConfigList,
) {
    (openers().show_newgrf_settings)(editable, show_params, exec_changes, config.cast());
}

/// `ShowMissingContentWindow` (`network/network_content.h`): show the content list window with all
/// missing grfs from the given list. It goes with #1519.
pub fn show_missing_content_window(list: *const GRFConfigList) {
    (openers().show_missing_content_window)(list.cast());
}
