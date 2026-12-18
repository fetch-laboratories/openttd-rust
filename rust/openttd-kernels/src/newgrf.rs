/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf.h`: base for the `NewGRF` implementation, with `GetGlobalVariable`
//! (`newgrf/newgrf_act0_globalvar.cpp`) and `GetActiveCargoLabel` (`newgrf.cpp`).
//!
//! `GRFFile` stays a C++ record in `_grf_files` until its port (#669). Rust reads its members
//! through a [`GRFFileRef`], whose methods call the shared table's member readers.
use crate::base_bitset_type;
use crate::bitmath_func::{gb, sb};
use crate::cargo_registry::{Labels, get_cargo_type_by_label};
use crate::cargo_type::{CargoLabel, CargoType, MixedCargoType};
use crate::landscape_type::LandscapeType;
use crate::math::clamp;
use crate::newgrf_callbacks::CanalCallbackMasks;
use crate::newgrf_config::GRFPalette;
use crate::newgrf_engine::VEHICLEINFO_FULL_VEHICLE_WIDTH;
use crate::rail::get_rail_type_info;
use crate::rail_type::RailType;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::SettingsProfile;
use crate::tile_type::TILE_HEIGHT;
use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, convert_date_to_ymd, convert_ymd_to_date, is_leap_year,
};
use crate::timer_game_common::{calendar_date, calendar_date_fract, calendar_year};
use crate::type_registry::{RailTypeLabels, RailTypeMap, RoadTypeLabels, RoadTypeMap};
use std::ffi::c_void;
use std::ptr::NonNull;

/// `CanalFeature`: list of different canal 'features'. Each feature gets an entry in the canal
/// spritegroup table.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CanalFeature(u8);
crate::enum_type::impl_underlying!(CanalFeature, u8);
impl CanalFeature {
    /// `CF_END`.
    pub const CF_END: Self = Self(9);
}

/// `GrfLoadingStage`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrfLoadingStage(u8);
crate::enum_type::impl_underlying!(GrfLoadingStage, u8; to_underlying);
crate::enum_type::impl_increment!(GrfLoadingStage, u8; increment);
impl GrfLoadingStage {
    /// `GLS_FILESCAN`.
    pub const GLS_FILESCAN: Self = Self(0);
    /// `GLS_SAFETYSCAN`.
    pub const GLS_SAFETYSCAN: Self = Self(1);
    /// `GLS_LABELSCAN`.
    pub const GLS_LABELSCAN: Self = Self(2);
    /// `GLS_INIT`.
    pub const GLS_INIT: Self = Self(3);
    /// `GLS_RESERVE`.
    pub const GLS_RESERVE: Self = Self(4);
    /// `GLS_ACTIVATION`.
    pub const GLS_ACTIVATION: Self = Self(5);
    /// `GLS_END`.
    pub const GLS_END: Self = Self(6);
}

/// `GrfMiscBit`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrfMiscBit(u8);
#[allow(
    non_upper_case_globals,
    reason = "the enumerator names of the original GrfMiscBit (newgrf.h)"
)]
impl GrfMiscBit {
    /// Use 32 pixels per train vehicle in depot gui and vehicle details. Never set in the
    /// global variable; see `GRFFile::traininfo_vehicle_width`.
    pub const TrainWidth32Pixels: Self = Self(3);
    /// `AmbientSoundCallback`.
    pub const AmbientSoundCallback: Self = Self(4);
    /// `SecondRockyTileSet`.
    pub const SecondRockyTileSet: Self = Self(6);
}

/// `GrfMiscBits`, `EnumBitSet<GrfMiscBit, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrfMiscBits(u8);
crate::strong_typedef_type::impl_base!(GrfMiscBits, u8);
impl GrfMiscBits {
    /// `BaseBitSet::Test`: whether the bit is set.
    #[must_use]
    pub const fn test(self, bit: GrfMiscBit) -> bool {
        base_bitset_type::test(self.0 as u64, bit.0)
    }
    /// `BaseBitSet::Set`: set the bit.
    pub const fn set(&mut self, bit: GrfMiscBit) {
        self.0 = base_bitset_type::set_u8(self.0, bit.0);
    }
    /// Native `EnumBitSet` construction from one element.
    #[must_use]
    pub const fn from_element(bit: GrfMiscBit) -> Self {
        Self(base_bitset_type::set_u8(0, bit.0))
    }
    /// `BaseBitSet::Reset`: clear the bit.
    pub const fn reset(&mut self, bit: GrfMiscBit) {
        self.0 = base_bitset_type::reset_u8(self.0, bit.0);
    }
    /// Native `BaseBitSet::Set(other)`: set every element of `other`.
    pub const fn set_all(&mut self, other: Self) {
        self.0 |= other.0;
    }
    /// Native `BaseBitSet::Reset(other)`: clear every element of `other`.
    pub const fn reset_all(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}
impl std::ops::BitAnd for GrfMiscBits {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}
/// `ShoreReplacement`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShoreReplacement(u8);
crate::enum_type::impl_underlying!(ShoreReplacement, u8);
impl ShoreReplacement {
    /// No shore sprites were replaced.
    pub const SHORE_REPLACE_NONE: Self = Self(0);
    /// Shore sprites were replaced by Action5.
    pub const SHORE_REPLACE_ACTION_5: Self = Self(1);
    /// Shore sprites were replaced by `ActionA` (using grass tiles for the corner-shores).
    pub const SHORE_REPLACE_ACTION_A: Self = Self(2);
    /// Only corner-shores were loaded by Action5 (openttd(w/d).grf only).
    pub const SHORE_REPLACE_ONLY_NEW: Self = Self(3);
}
/// `TramReplacement`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TramReplacement(u8);
crate::enum_type::impl_underlying!(TramReplacement, u8);
impl TramReplacement {
    /// No tram depot graphics were loaded.
    pub const TRAMWAY_REPLACE_DEPOT_NONE: Self = Self(0);
    /// Electrified depot graphics with tram track were loaded.
    pub const TRAMWAY_REPLACE_DEPOT_WITH_TRACK: Self = Self(1);
    /// Electrified depot graphics without tram track were loaded.
    pub const TRAMWAY_REPLACE_DEPOT_NO_TRACK: Self = Self(2);
}

/// `GrfSpecFeature`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrfSpecFeature(u8);
crate::enum_type::impl_underlying!(GrfSpecFeature, u8);

impl GrfSpecFeature {
    /// `GSF_TRAINS`.
    pub const GSF_TRAINS: Self = Self(0);
    /// `GSF_ROADVEHICLES`.
    pub const GSF_ROADVEHICLES: Self = Self(1);
    /// `GSF_SHIPS`.
    pub const GSF_SHIPS: Self = Self(2);
    /// `GSF_AIRCRAFT`.
    pub const GSF_AIRCRAFT: Self = Self(3);
    /// `GSF_STATIONS`.
    pub const GSF_STATIONS: Self = Self(4);
    /// `GSF_CANALS`.
    pub const GSF_CANALS: Self = Self(5);
    /// `GSF_BRIDGES`.
    pub const GSF_BRIDGES: Self = Self(6);
    /// `GSF_HOUSES`.
    pub const GSF_HOUSES: Self = Self(7);
    /// `GSF_GLOBALVAR`.
    pub const GSF_GLOBALVAR: Self = Self(8);
    /// `GSF_INDUSTRYTILES`.
    pub const GSF_INDUSTRYTILES: Self = Self(9);
    /// `GSF_INDUSTRIES`.
    pub const GSF_INDUSTRIES: Self = Self(10);
    /// `GSF_CARGOES`.
    pub const GSF_CARGOES: Self = Self(11);
    /// `GSF_SOUNDFX`.
    pub const GSF_SOUNDFX: Self = Self(12);
    /// `GSF_AIRPORTS`.
    pub const GSF_AIRPORTS: Self = Self(13);
    /// `GSF_SIGNALS`.
    pub const GSF_SIGNALS: Self = Self(14);
    /// `GSF_OBJECTS`.
    pub const GSF_OBJECTS: Self = Self(15);
    /// `GSF_RAILTYPES`.
    pub const GSF_RAILTYPES: Self = Self(16);
    /// `GSF_AIRPORTTILES`.
    pub const GSF_AIRPORTTILES: Self = Self(17);
    /// `GSF_ROADTYPES`.
    pub const GSF_ROADTYPES: Self = Self(18);
    /// `GSF_TRAMTYPES`.
    pub const GSF_TRAMTYPES: Self = Self(19);
    /// `GSF_ROADSTOPS`.
    pub const GSF_ROADSTOPS: Self = Self(20);
    /// `GSF_BADGES`.
    pub const GSF_BADGES: Self = Self(21);
    /// `GSF_END`.
    pub const GSF_END: Self = Self(22);

    /// Unspecified feature, default badge.
    pub const GSF_DEFAULT: Self = Self::GSF_END;
    /// Fake town `GrfSpecFeature` for `NewGRF` debugging (parent scope).
    pub const GSF_FAKE_TOWNS: Self = Self::GSF_END;
    /// End of the fake features.
    pub const GSF_FAKE_END: Self = Self(23);

    /// `GSF_ORIGINAL_STRINGS`.
    pub const GSF_ORIGINAL_STRINGS: Self = Self(0x48);

    /// An invalid spec feature.
    pub const GSF_INVALID: Self = Self(0xFF);
}

/// `GrfSpecFeatures`, `EnumBitSet<GrfSpecFeature, uint32_t, GrfSpecFeature::GSF_END>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrfSpecFeatures(u32);
crate::strong_typedef_type::impl_base!(GrfSpecFeatures, u32; base);

impl GrfSpecFeatures {
    /// Empty bit set.
    pub const EMPTY: Self = Self(0);
    /// `BaseBitSet::Set`: set the feature.
    pub const fn set(&mut self, element: GrfSpecFeature) {
        self.0 = base_bitset_type::set_u32(self.0, element.0);
    }
}

/// `INVALID_GRFID`.
pub const INVALID_GRFID: u32 = 0xFFFF_FFFF;

/// `GRFFile`: dynamic data of a loaded `NewGRF`; opaque, and read through a [`GRFFileRef`].
#[repr(C)]
pub struct GRFFile {
    _private: [u8; 0],
}

/// A `const GRFFile *` the original dereferences, with the shared table whose member readers
/// its methods call.
///
/// The records live in C++'s `_grf_files` and are destroyed only by the loader's reset
/// (`ResetNewGRFData`'s `_grf_files.clear()`), which runs during `NewGRF` loading, outside
/// the game loop and command execution. A handle is a call-time value: it is formed in the
/// current entry from the loader's current file, a spec's `grf_prop.grffile`, a resolver's
/// `grffile` or a registry the same reset clears (`_gcl`), is never stored, and neither it
/// nor anything borrowed from it is used after a call that can run that reset. A record or
/// registry that keeps a file holds `*const GRFFile`.
#[derive(Clone, Copy)]
pub(crate) struct GRFFileRef<'a> {
    shared: &'a Shared,
    grffile: NonNull<GRFFile>,
}

impl<'a> GRFFileRef<'a> {
    /// The handle of a file the original dereferences without a test.
    ///
    /// # Safety
    /// `grffile` is a live record, as the type states. In a test, it may instead be live
    /// stand-in storage when every use of the pointer, through the handle's readers or
    /// forwarded by `as_ptr()` to any table, reaches only stubs that receive the address and
    /// never read its bytes.
    #[allow(unsafe_code, reason = "declares the caller's liveness contract")]
    pub(crate) unsafe fn of(shared: &'a Shared, grffile: *const GRFFile) -> Self {
        // A null file is a broken caller contract, as the native dereference would be.
        Self {
            shared,
            grffile: NonNull::new(grffile.cast_mut())
                .expect("caller contract requires non-null GRFFile"),
        }
    }

    /// The handle of a file the original tests for null, or `None` for a null file.
    ///
    /// # Safety
    /// A non-null `grffile` is a live record, as the type states.
    #[allow(unsafe_code, reason = "declares the caller's liveness contract")]
    pub(crate) unsafe fn new(shared: &'a Shared, grffile: *const GRFFile) -> Option<Self> {
        NonNull::new(grffile.cast_mut()).map(|grffile| Self { shared, grffile })
    }

    /// The shared table the handle's readers and writers call.
    pub(crate) const fn shared(self) -> &'a Shared {
        self.shared
    }

    /// The record itself, for a service that takes the file.
    pub(crate) fn as_ptr(self) -> *const GRFFile {
        self.grffile.as_ptr()
    }

    fn file(self) -> *const c_void {
        self.grffile.as_ptr().cast()
    }

    /// The record, for a member writer. The loader writes the file it is loading
    /// (`_cur_gps.grffile`, a `GRFFile *`).
    fn file_mut(self) -> *mut c_void {
        self.grffile.as_ptr().cast()
    }

    /// `GRFFile::grfid`.
    pub(crate) fn grfid(self) -> u32 {
        (self.shared.grf_file_id)(self.file())
    }

    /// Store `GRFFile::grfid`.
    pub(crate) fn set_grfid(self, grfid: u32) {
        (self.shared.grf_file_set_grfid)(self.grffile.as_ptr(), grfid);
    }

    /// `GRFFile::grf_version`.
    pub(crate) fn grf_version(self) -> u8 {
        (self.shared.grf_file_version)(self.file())
    }

    /// Store `GRFFile::grf_version`.
    pub(crate) fn set_grf_version(self, grf_version: u8) {
        (self.shared.grf_file_set_grf_version)(self.grffile.as_ptr(), grf_version);
    }

    /// `GRFFile::filename`, borrowed from this handle.
    #[allow(unsafe_code, reason = "the record's live std::string bytes")]
    pub(crate) fn filename(&self) -> &[u8] {
        // SAFETY: The record is live for the handle's interval (the type's contract), and the
        // returned slice borrows the handle.
        unsafe { (self.shared.grf_file_name)(self.file()).bytes() }
    }

    /// `std::size(GRFFile::badge_list)`.
    pub(crate) fn badge_list_size(self) -> usize {
        (self.shared.grf_file_badge_list_size)(self.as_ptr())
    }

    /// `GRFFile::badge_list[index]`: the global ID of the file's local badge `index`.
    pub(crate) fn badge_list(self, index: usize) -> crate::newgrf_badge_type::BadgeID {
        crate::newgrf_badge_type::BadgeID::from_base((self.shared.grf_file_badge_list)(
            self.as_ptr(),
            index,
        ))
    }

    /// `GRFFile::badge_map.find(id)`: the badge the file's local ID maps to, if any.
    pub(crate) fn badge_map_find(self, id: u16) -> Option<crate::newgrf_badge_type::BadgeID> {
        let mut badge = 0;
        (self.shared.grf_file_badge_map_find)(self.as_ptr(), id, &raw mut badge)
            .then_some(crate::newgrf_badge_type::BadgeID::from_base(badge))
    }

    /// `GRFFile::badge_list.clear()`.
    pub(crate) fn badge_list_clear(self) {
        (self.shared.grf_file_badge_list_clear)(self.grffile.as_ptr());
    }

    /// `GRFFile::badge_list.reserve(size)`.
    pub(crate) fn badge_list_reserve(self, size: usize) {
        (self.shared.grf_file_badge_list_reserve)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::badge_list.push_back(index)`.
    pub(crate) fn badge_list_push_back(self, index: crate::newgrf_badge_type::BadgeID) {
        (self.shared.grf_file_badge_list_push_back)(self.grffile.as_ptr(), index.base());
    }

    /// `GRFFile::badge_map[id] = index`.
    pub(crate) fn set_badge_map(self, id: u16, index: crate::newgrf_badge_type::BadgeID) {
        (self.shared.grf_file_set_badge_map)(self.grffile.as_ptr(), id, index.base());
    }

    /// Store `GRFFile::canal_local_properties[id].callback_mask`.
    pub(crate) fn set_canal_local_properties_callback_mask(
        self,
        id: usize,
        callback_mask: CanalCallbackMasks,
    ) {
        (self
            .shared
            .grf_file_set_canal_local_properties_callback_mask)(
            self.grffile.as_ptr(),
            id,
            callback_mask.base(),
        );
    }

    /// Store `GRFFile::canal_local_properties[id].flags`.
    pub(crate) fn set_canal_local_properties_flags(self, id: usize, flags: u8) {
        (self.shared.grf_file_set_canal_local_properties_flags)(self.grffile.as_ptr(), id, flags);
    }

    /// Store `GRFFile::price_base_multipliers[id]`.
    pub(crate) fn set_price_base_multipliers(self, id: usize, multiplier: i8) {
        (self.shared.grf_file_set_price_base_multipliers)(self.grffile.as_ptr(), id, multiplier);
    }

    /// Store `GRFFile::language_map[langid].plural_form`, which creates the map's entry.
    pub(crate) fn set_language_map_plural_form(self, langid: u8, plural_form: i32) {
        (self.shared.grf_file_language_map_set_plural_form)(
            self.grffile.as_ptr(),
            langid,
            plural_form,
        );
    }

    /// `GRFFile::language_map[langid].gender_map.push_back(map)`.
    pub(crate) fn language_map_gender_map_push_back(
        self,
        langid: u8,
        newgrf_id: u8,
        openttd_id: u8,
    ) {
        (self.shared.grf_file_language_map_gender_map_push_back)(
            self.grffile.as_ptr(),
            langid,
            newgrf_id,
            openttd_id,
        );
    }

    /// `GRFFile::language_map[langid].case_map.push_back(map)`.
    pub(crate) fn language_map_case_map_push_back(self, langid: u8, newgrf_id: u8, openttd_id: u8) {
        (self.shared.grf_file_language_map_case_map_push_back)(
            self.grffile.as_ptr(),
            langid,
            newgrf_id,
            openttd_id,
        );
    }

    /// `GRFFile::grf_features.Set(feature)`: mark the feature as used by the file.
    pub(crate) fn grf_features_set(self, feature: GrfSpecFeature) {
        (self.shared.grf_file_grf_features_set)(self.grffile.as_ptr(), feature.0);
    }

    /// `GRFFile::cargo_map`: inverse cargo translation table (`CargoType` -> local ID).
    pub(crate) fn cargo_map(self, cargo: CargoType) -> u8 {
        (self.shared.grf_cargo_map)(self.file(), cargo.base())
    }

    /// `GRFFile::cargo_list`: cargo translation table (local ID -> label), live until the
    /// next write to it.
    pub(crate) fn cargo_list(self) -> Labels {
        (self.shared.grf_file_cargo_list)(self.file())
    }

    /// `GRFFile::cargo_list.assign(labels.begin(), labels.end())`.
    pub(crate) fn cargo_list_assign(self, labels: Labels) {
        (self.shared.grf_file_cargo_list_assign)(self.file_mut(), labels);
    }

    /// `GRFFile::cargo_list.resize(size, label)`.
    pub(crate) fn cargo_list_resize(self, size: usize, label: CargoLabel) {
        (self.shared.grf_file_cargo_list_resize)(self.file_mut(), size, label.base());
    }

    /// Store `GRFFile::cargo_list[id]`.
    pub(crate) fn set_cargo_list(self, id: u32, label: CargoLabel) {
        (self.shared.grf_file_set_cargo_list)(self.file_mut(), id, label.base());
    }

    /// `GRFFile::cargo_list_is_fallback`: set if cargo types have been created but a cargo
    /// list has not been installed.
    pub(crate) fn cargo_list_is_fallback(self) -> bool {
        (self.shared.grf_file_cargo_list_is_fallback)(self.file())
    }

    /// Store `GRFFile::cargo_list_is_fallback`.
    pub(crate) fn set_cargo_list_is_fallback(self, cargo_list_is_fallback: bool) {
        (self.shared.grf_file_set_cargo_list_is_fallback)(self.file_mut(), cargo_list_is_fallback);
    }

    /// `GRFFile::cargo_map.fill(value)`.
    pub(crate) fn cargo_map_fill(self, value: u8) {
        (self.shared.grf_file_cargo_map_fill)(self.file_mut(), value);
    }

    /// Store `GRFFile::cargo_map[cargo]`.
    pub(crate) fn set_cargo_map(self, cargo: CargoType, value: u8) {
        (self.shared.grf_file_set_cargo_map)(self.file_mut(), cargo.base(), value);
    }

    /// `GRFFile::railtype_list`: railtype translation table, live until the next write to it.
    pub(crate) fn railtype_list(self) -> RailTypeLabels {
        (self.shared.grf_file_railtype_list)(self.file())
    }

    /// `GRFFile::roadtype_list`: roadtype translation table (road), live until the next write
    /// to it.
    pub(crate) fn roadtype_list(self) -> RoadTypeLabels {
        (self.shared.grf_file_roadtype_list)(self.file())
    }

    /// `GRFFile::tramtype_list`: roadtype translation table (tram), live until the next write
    /// to it.
    pub(crate) fn tramtype_list(self) -> RoadTypeLabels {
        (self.shared.grf_file_tramtype_list)(self.file())
    }

    /// `GRFFile::railtype_map`: the file's rail type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn railtype_map(self) -> RailTypeMap {
        (self.shared.grf_file_railtype_map)(self.file_mut())
    }

    /// `GRFFile::roadtype_map`: the file's road type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn roadtype_map(self) -> RoadTypeMap {
        (self.shared.grf_file_roadtype_map)(self.file_mut())
    }

    /// `GRFFile::tramtype_map`: the file's tram type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn tramtype_map(self) -> RoadTypeMap {
        (self.shared.grf_file_tramtype_map)(self.file_mut())
    }

    /// `GRFFile::GetParam`: get GRF Parameter with range checking.
    pub(crate) fn get_param(self, number: u32) -> u32 {
        // Note: We implicitly test for number < this->param.size() and return 0 for invalid
        // parameters. In fact this is the more important test, as param is zeroed anyway.
        (self.shared.grf_parameter)(self.file(), number)
    }

    /// `GRFFile::sound_offset`.
    pub(crate) fn sound_offset(self) -> u32 {
        (self.shared.grf_file_sound_offset)(self.as_ptr())
    }

    /// Store `GRFFile::sound_offset`.
    pub(crate) fn set_sound_offset(self, sound_offset: u32) {
        (self.shared.grf_file_set_sound_offset)(self.grffile.as_ptr(), sound_offset);
    }

    /// `GRFFile::num_sounds`.
    pub(crate) fn num_sounds(self) -> u16 {
        (self.shared.grf_file_num_sounds)(self.as_ptr())
    }

    /// Store `GRFFile::num_sounds`.
    pub(crate) fn set_num_sounds(self, num_sounds: u16) {
        (self.shared.grf_file_set_num_sounds)(self.grffile.as_ptr(), num_sounds);
    }

    /// `GRFFile::param.size()`.
    pub(crate) fn param_size(self) -> usize {
        (self.shared.grf_file_param_size)(self.as_ptr())
    }

    /// `GRFFile::param.resize(size)`, filling with zeroes.
    pub(crate) fn param_resize(self, size: usize) {
        (self.shared.grf_file_param_resize)(self.grffile.as_ptr(), size);
    }

    /// Store `GRFFile::param[index]`.
    pub(crate) fn set_param(self, index: usize, value: u32) {
        (self.shared.grf_file_set_param)(self.grffile.as_ptr(), index, value);
    }

    /// `GRFFile::traininfo_vehicle_pitch`: vertical offset for drawing train images in depot
    /// GUI and vehicle details.
    pub(crate) fn traininfo_vehicle_pitch(self) -> i32 {
        (self.shared.grf_file_traininfo_vehicle_pitch)(self.file())
    }

    /// Store `GRFFile::traininfo_vehicle_pitch`.
    pub(crate) fn set_traininfo_vehicle_pitch(self, traininfo_vehicle_pitch: i32) {
        (self.shared.grf_file_set_traininfo_vehicle_pitch)(
            self.grffile.as_ptr(),
            traininfo_vehicle_pitch,
        );
    }

    /// `GRFFile::traininfo_vehicle_width`: width (in pixels) of a 8/8 train vehicle in depot
    /// GUI and vehicle details.
    pub(crate) fn traininfo_vehicle_width(self) -> u32 {
        (self.shared.grf_file_traininfo_vehicle_width)(self.file())
    }

    /// Store `GRFFile::traininfo_vehicle_width`.
    pub(crate) fn set_traininfo_vehicle_width(self, traininfo_vehicle_width: u32) {
        (self.shared.grf_file_set_traininfo_vehicle_width)(
            self.grffile.as_ptr(),
            traininfo_vehicle_width,
        );
    }

    /// `GRFFile::airportspec.size()`: the number of `AirportSpec` slots of the file.
    pub(crate) fn airportspec_size(self) -> usize {
        (self.shared.grf_file_airportspec_size)(self.as_ptr())
    }

    /// `GRFFile::airportspec.resize(size)`.
    pub(crate) fn airportspec_resize(self, size: usize) {
        (self.shared.grf_file_airportspec_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::airportspec[id].get()`: the `AirportSpec` of local ID `id`, or null where none is
    /// defined. As the original, the index is not tested against the size.
    pub(crate) fn airportspec_get(self, id: usize) -> *mut crate::station_cmd::AirportSpec {
        (self.shared.grf_file_airportspec_get)(self.as_ptr(), id)
    }

    /// `GRFFile::airportspec[id] = std::make_unique<AirportSpec>(*source)`: define the `AirportSpec` of local
    /// ID `id` as a copy of `source`, and return it.
    pub(crate) fn airportspec_make_unique(
        self,
        id: usize,
        source: *const crate::station_cmd::AirportSpec,
    ) -> *mut crate::station_cmd::AirportSpec {
        (self.shared.grf_file_airportspec_make_unique)(self.grffile.as_ptr(), id, source)
    }

    /// `GRFFile::airportspec.clear()`.
    pub(crate) fn airportspec_clear(self) {
        (self.shared.grf_file_airportspec_clear)(self.grffile.as_ptr());
    }

    /// `GRFFile::airportspec.shrink_to_fit()`.
    pub(crate) fn airportspec_shrink_to_fit(self) {
        (self.shared.grf_file_airportspec_shrink_to_fit)(self.grffile.as_ptr());
    }

    /// `GRFFile::airtspec.size()`: the number of `AirportTileSpec` slots of the file.
    pub(crate) fn airtspec_size(self) -> usize {
        (self.shared.grf_file_airtspec_size)(self.as_ptr())
    }

    /// `GRFFile::airtspec.resize(size)`.
    pub(crate) fn airtspec_resize(self, size: usize) {
        (self.shared.grf_file_airtspec_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::airtspec[id].get()`: the `AirportTileSpec` of local ID `id`, or null where none is
    /// defined. As the original, the index is not tested against the size.
    pub(crate) fn airtspec_get(self, id: usize) -> *mut crate::newgrf_airport::AirportTileSpec {
        (self.shared.grf_file_airtspec_get)(self.as_ptr(), id)
    }

    /// `GRFFile::airtspec[id] = std::make_unique<AirportTileSpec>(*source)`: define the `AirportTileSpec` of local
    /// ID `id` as a copy of `source`, and return it.
    pub(crate) fn airtspec_make_unique(
        self,
        id: usize,
        source: *const crate::newgrf_airport::AirportTileSpec,
    ) -> *mut crate::newgrf_airport::AirportTileSpec {
        (self.shared.grf_file_airtspec_make_unique)(self.grffile.as_ptr(), id, source)
    }

    /// `GRFFile::airtspec.clear()`.
    pub(crate) fn airtspec_clear(self) {
        (self.shared.grf_file_airtspec_clear)(self.grffile.as_ptr());
    }

    /// `GRFFile::airtspec.shrink_to_fit()`.
    pub(crate) fn airtspec_shrink_to_fit(self) {
        (self.shared.grf_file_airtspec_shrink_to_fit)(self.grffile.as_ptr());
    }

    /// `GRFFile::housespec.size()`: the number of `HouseSpec` slots of the file.
    pub(crate) fn housespec_size(self) -> usize {
        (self.shared.grf_file_housespec_size)(self.as_ptr())
    }

    /// `GRFFile::housespec.resize(size)`.
    pub(crate) fn housespec_resize(self, size: usize) {
        (self.shared.grf_file_housespec_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::housespec[id].get()`: the `HouseSpec` of local ID `id`, or null where none is
    /// defined. As the original, the index is not tested against the size.
    pub(crate) fn housespec_get(self, id: usize) -> *mut crate::house::HouseSpec {
        (self.shared.grf_file_housespec_get)(self.as_ptr(), id)
    }

    /// `GRFFile::housespec[id] = std::make_unique<HouseSpec>(*source)`: define the `HouseSpec` of
    /// local ID `id` as a copy of `source`, and return it.
    pub(crate) fn housespec_make_unique(
        self,
        id: usize,
        source: *const crate::house::HouseSpec,
    ) -> *mut crate::house::HouseSpec {
        (self.shared.grf_file_housespec_make_unique)(self.grffile.as_ptr(), id, source)
    }

    /// `GRFFile::housespec.clear()`.
    pub(crate) fn housespec_clear(self) {
        (self.shared.grf_file_housespec_clear)(self.grffile.as_ptr());
    }

    /// `GRFFile::housespec.shrink_to_fit()`.
    pub(crate) fn housespec_shrink_to_fit(self) {
        (self.shared.grf_file_housespec_shrink_to_fit)(self.grffile.as_ptr());
    }

    /// `GRFFile::objectspec.resize(size)`.
    pub(crate) fn objectspec_resize(self, size: usize) {
        (self.shared.grf_file_objectspec_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::objectspec[id] = std::make_unique<ObjectSpec>()`: the new spec.
    pub(crate) fn objectspec_make_unique(self, id: usize) -> *mut crate::objects::ObjectSpec {
        (self.shared.grf_file_objectspec_make_unique)(self.grffile.as_ptr(), id)
    }

    /// `GRFFile::objectspec.size()`: the number of `ObjectSpec` slots of the file.
    pub(crate) fn objectspec_size(self) -> usize {
        (self.shared.grf_file_objectspec_size)(self.as_ptr())
    }

    /// `GRFFile::objectspec[id].get()`: the `ObjectSpec` of local ID `id`, or null where none
    /// is defined. As the original, the index is not tested against the size.
    pub(crate) fn objectspec_get(self, id: usize) -> *mut crate::objects::ObjectSpec {
        (self.shared.grf_file_objectspec_get)(self.as_ptr(), id)
    }

    /// `GRFFile::stations.size()`: the number of `StationSpec` slots of the file.
    pub(crate) fn stations_size(self) -> usize {
        (self.shared.grf_file_stations_size)(self.as_ptr())
    }

    /// `GRFFile::stations.resize(size)`.
    pub(crate) fn stations_resize(self, size: usize) {
        (self.shared.grf_file_stations_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::stations[id].get()`: the `StationSpec` of local ID `id`, or null where none is defined. As
    /// the original, the index is not tested against the size.
    pub(crate) fn stations_get(self, id: usize) -> *mut crate::station_cmd::RailSpec {
        (self.shared.grf_file_stations_get)(self.as_ptr(), id)
    }

    /// `GRFFile::stations[id] = std::make_unique<StationSpec>()`: define the `StationSpec` of local ID `id`, and
    /// return it.
    pub(crate) fn stations_make_unique(self, id: usize) -> *mut crate::station_cmd::RailSpec {
        (self.shared.grf_file_stations_make_unique)(self.grffile.as_ptr(), id)
    }

    /// `GRFFile::roadstops.size()`: the number of `RoadStopSpec` slots of the file.
    pub(crate) fn roadstops_size(self) -> usize {
        (self.shared.grf_file_roadstops_size)(self.as_ptr())
    }

    /// `GRFFile::roadstops.resize(size)`.
    pub(crate) fn roadstops_resize(self, size: usize) {
        (self.shared.grf_file_roadstops_resize)(self.grffile.as_ptr(), size);
    }

    /// `GRFFile::roadstops[id].get()`: the `RoadStopSpec` of local ID `id`, or null where none is defined. As
    /// the original, the index is not tested against the size.
    pub(crate) fn roadstops_get(self, id: usize) -> *mut crate::station_cmd::RoadSpec {
        (self.shared.grf_file_roadstops_get)(self.as_ptr(), id)
    }

    /// `GRFFile::roadstops[id] = std::make_unique<RoadStopSpec>()`: define the `RoadStopSpec` of local ID `id`, and
    /// return it.
    pub(crate) fn roadstops_make_unique(self, id: usize) -> *mut crate::station_cmd::RoadSpec {
        (self.shared.grf_file_roadstops_make_unique)(self.grffile.as_ptr(), id)
    }
}

/// The global-variable table: the C++ globals and `GRFConfig` readers `GetGlobalVariable`
/// and `HasGrfMiscBit` read.
#[repr(C)]
pub struct Services {
    /// `GetGRFConfig(grfid, mask)`.
    pub(crate) get_grf_config: extern "C" fn(u32, u32) -> *mut c_void,
    /// `_misc_grf_features`.
    pub(crate) misc_grf_features: extern "C" fn() -> u8,
    /// `_openttd_newgrf_version`.
    openttd_newgrf_version: extern "C" fn() -> u32,
    /// `GRFConfig::palette` of a non-null config.
    pub(crate) palette: extern "C" fn(*const c_void) -> u8,
    /// Store `_misc_grf_features`.
    pub(crate) set_misc_grf_features: extern "C" fn(u8),
    /// The shared table.
    pub(crate) shared: *const Shared,
}
impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn shared(&self) -> &Shared {
        // SAFETY: Both tables are process-lifetime.
        unsafe { &*self.shared }
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGlobalVariableServices" ["storage"] => Services { get_grf_config, misc_grf_features, openttd_newgrf_version, palette, set_misc_grf_features, shared };
}

/// `HasGrfMiscBit`: check for grf miscellaneous bits.
pub(crate) fn has_grf_misc_bit(s: &Services, bit: GrfMiscBit) -> bool {
    GrfMiscBits((s.misc_grf_features)()).test(bit)
}

/// `GetGlobalVariable`: the value of global variable `param`, or `None` where the original
/// returns false and leaves `*value` unwritten. Variables `0x0D`, `0x0E`, `0x1E` and `0x20`
/// dereference `grffile`, as the original does.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Clamp's int overload over a uint product, the uint32_t stores and GB(TimerGameTick::counter, 0, 16) of GetGlobalVariable (newgrf/newgrf_act0_globalvar.cpp)"
)]
pub(crate) fn get_global_variable(
    s: &Services,
    param: u8,
    grffile: Option<GRFFileRef<'_>>,
) -> Option<u32> {
    let shared = s.shared();
    // The cases that dereference the file take it as the original does.
    let file = || grffile.expect("global variable requires active GRFFile");
    let value = match param {
        // current date
        0x00 => std::cmp::max(
            calendar_date() - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR,
            CalendarDate::from_base(0),
        )
        .base() as u32,

        // current year
        0x01 => {
            (clamp(
                calendar_year().base(),
                CalendarTime::ORIGINAL_BASE_YEAR.base(),
                CalendarTime::ORIGINAL_MAX_YEAR.base(),
            ) - CalendarTime::ORIGINAL_BASE_YEAR.base()) as u32
        }

        // detailed date information: month of year (bit 0-7), day of month (bit 8-12), leap year (bit 15), day of year (bit 16-24)
        0x02 => {
            let ymd = convert_date_to_ymd(calendar_date());
            let start_of_year = convert_ymd_to_date(ymd.year, 0, 1);
            u32::from(ymd.month)
                | (u32::from(ymd.day) - 1) << 8
                | if is_leap_year(ymd.year) { 1 << 15 } else { 0 }
                | ((calendar_date() - start_of_year).base() as u32) << 16
        }

        // current climate, 0=temp, 1=arctic, 2=trop, 3=toyland
        0x03 => u32::from(shared.settings().landscape().to_underlying()),

        // road traffic side, bit 4 clear=left, set=right
        0x06 => u32::from(shared.settings().road_side()) << 4,

        // date fraction
        0x09 => u32::from(calendar_date_fract()) * 885,

        // animation counter
        0x0A => gb((shared.tick_counter)() as u32, 0, 16),

        // TTDPatch version
        0x0B => {
            let major: u32 = 2;
            let minor: u32 = 6;
            let revision: u32 = 1; // special case: 2.0.1 is 2.0.10
            let build: u32 = 1382;
            (major << 24) | (minor << 20) | (revision << 16) | build
        }

        // TTD Version, 00=DOS, 01=Windows
        0x0D => {
            let config = (s.get_grf_config)(file().grfid(), u32::MAX);
            u32::from((s.palette)(config) & GRFPalette::GRFP_USE_MASK.to_underlying())
        }

        // Y-offset for train sprites
        0x0E => file().traininfo_vehicle_pitch() as u32,

        // Rail track type cost factors
        0x0F => {
            let mut value = 0;
            let cost_multiplier = |rt| u32::from(get_rail_type_info(shared, rt).cost_multiplier());
            sb(&mut value, 0, 8, cost_multiplier(RailType::RAILTYPE_RAIL)); // normal rail
            if shared.settings().disable_elrails() {
                // skip elrail multiplier - disabled
                sb(&mut value, 8, 8, cost_multiplier(RailType::RAILTYPE_MONO)); // monorail
            } else {
                sb(
                    &mut value,
                    8,
                    8,
                    cost_multiplier(RailType::RAILTYPE_ELECTRIC),
                ); // electrified railway
                // Skip monorail multiplier - no space in result
            }
            sb(
                &mut value,
                16,
                8,
                cost_multiplier(RailType::RAILTYPE_MAGLEV),
            ); // maglev
            value
        }

        // current rail tool type
        0x11 => 0, // constant fake value to avoid desync

        // Game mode
        0x12 => u32::from(crate::session::game_mode().to_underlying()),

        // case 0x13: // Tile refresh offset to left    not implemented
        // case 0x14: // Tile refresh offset to right   not implemented
        // case 0x15: // Tile refresh offset upwards    not implemented
        // case 0x16: // Tile refresh offset downwards  not implemented
        // case 0x17: // temperate snow line            not implemented

        // Always -1
        0x1A => u32::MAX,

        // Display options
        0x1B => 0x3F, // constant fake value to avoid desync

        // TTD Platform, 00=TTDPatch, 01=OpenTTD
        0x1D => 1,

        // Miscellaneous GRF features
        0x1E => {
            let mut bits = GrfMiscBits((s.misc_grf_features)());

            // Add the local flags
            native_assert!(!bits.test(GrfMiscBit::TrainWidth32Pixels));
            if file().traininfo_vehicle_width() == VEHICLEINFO_FULL_VEHICLE_WIDTH {
                bits.set(GrfMiscBit::TrainWidth32Pixels);
            }

            u32::from(bits.0)
        }

        // case 0x1F: // locale dependent settings not implemented to avoid desync

        // snow line height
        0x20 => {
            let snowline = crate::snow_line::get_snow_line(shared);
            if shared.settings().landscape() == LandscapeType::Arctic
                && snowline <= shared.settings().map_height_limit()
            {
                let height = u32::from(snowline)
                    * if file().grf_version() >= 8 {
                        1
                    } else {
                        TILE_HEIGHT
                    };
                // `Clamp`'s `int` overload takes the `uint` product.
                clamp(height as i32, 0, 0xFE) as u32
            } else {
                // No snow
                0xFF
            }
        }

        // OpenTTD version
        0x21 => (s.openttd_newgrf_version)(),

        // difficulty level
        0x22 => u32::from(SettingsProfile::SP_CUSTOM.to_underlying()),

        // long format date
        0x23 => calendar_date().base() as u32,

        // long format year
        0x24 => calendar_year().base() as u32,

        _ => return None,
    };
    Some(value)
}

/// `GetGlobalVariable` for C++ callers: writes `*value` only for a known variable, since
/// callers pass uninitialised storage and an unknown variable leaves it as it was.
///
/// # Safety
/// `s` is the process-lifetime table, `value` is writable and a non-null `grffile` is live.
#[allow(unsafe_code, reason = "export and the caller's output pointer")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_global_variable_abi(
    s: &Services,
    variable: u8,
    value: *mut u32,
    grffile: *const GRFFile,
) -> u8 {
    // SAFETY: The caller's file is live for this call.
    let grffile = unsafe { GRFFileRef::new(s.shared(), grffile) };
    match get_global_variable(s, variable, grffile) {
        Some(result) => {
            // SAFETY: The caller passes writable storage, possibly uninitialised.
            unsafe { value.write(result) };
            1
        }
        None => 0,
    }
}

/// The fork's `repr(C)` form of `std::variant<CargoLabel, MixedCargoType>`, which has no name
/// in the original: `value` is the label, or the `MixedCargoType` where `mixed` is set.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CargoLabelChoice {
    /// The label, or the widened `MixedCargoType`.
    pub value: u32,
    /// Whether `value` holds a `MixedCargoType`.
    pub mixed: bool,
}

/// `GetActiveCargoLabel(const std::initializer_list<CargoLabel> &)`: the first label of
/// `labels` that has a cargo type, or `CT_INVALID`.
pub(crate) fn get_active_cargo_label_of(labels: &[CargoLabel]) -> CargoLabel {
    for &label in labels {
        let cargo_type = get_cargo_type_by_label(label);
        if cargo_type != CargoType::INVALID_CARGO {
            return label;
        }
    }
    CargoLabel::CT_INVALID
}

/// `GetActiveCargoLabel(const std::variant<CargoLabel, MixedCargoType> &)`.
pub(crate) fn get_active_cargo_label(label: CargoLabelChoice) -> CargoLabel {
    if !label.mixed {
        return CargoLabel::from_base(label.value);
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the record widens the uint8_t enum MixedCargoType (cargo_type.h)"
    )]
    let mixed = MixedCargoType::from_underlying(label.value as u8);
    match mixed {
        MixedCargoType::MCT_LIVESTOCK_FRUIT => {
            get_active_cargo_label_of(&[CargoLabel::CT_LIVESTOCK, CargoLabel::CT_FRUIT])
        }
        MixedCargoType::MCT_GRAIN_WHEAT_MAIZE => get_active_cargo_label_of(&[
            CargoLabel::CT_GRAIN,
            CargoLabel::CT_WHEAT,
            CargoLabel::CT_MAIZE,
        ]),
        MixedCargoType::MCT_VALUABLES_GOLD_DIAMONDS => get_active_cargo_label_of(&[
            CargoLabel::CT_VALUABLES,
            CargoLabel::CT_GOLD,
            CargoLabel::CT_DIAMONDS,
        ]),
        _ => crate::services_assert::not_reached(),
    }
}

/// Test-only global-variable table with every leaf unreachable; its private fields keep it here.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    get_grf_config: crate::test_tables::unreachable2,
    misc_grf_features: crate::test_tables::unreachable0,
    openttd_newgrf_version: crate::test_tables::unreachable0,
    palette: crate::test_tables::unreachable1,
    set_misc_grf_features: crate::test_tables::unreachable1,
    shared: std::ptr::null(),
};

#[cfg(test)]
mod tests {
    use super::{GRFFileRef, GrfMiscBit, GrfMiscBits, TEST_TABLE, get_global_variable};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

    static MISC_GRF_FEATURES: AtomicU8 = AtomicU8::new(0);
    static TRAININFO_VEHICLE_WIDTH: AtomicU32 = AtomicU32::new(0);
    static FAILED_ASSERTIONS: AtomicU32 = AtomicU32::new(0);

    extern "C" fn misc_grf_features() -> u8 {
        MISC_GRF_FEATURES.load(Ordering::Relaxed)
    }
    extern "C" fn traininfo_vehicle_width(_: *const c_void) -> u32 {
        TRAININFO_VEHICLE_WIDTH.load(Ordering::Relaxed)
    }
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::Relaxed);
    }

    /// `newgrf/newgrf_act0_globalvar.cpp`'s variable `0x1E` asserts that the stored bits lack
    /// `TrainWidth32Pixels` and then sets it only for a file of the full width, 32.
    #[test]
    #[allow(unsafe_code)] // A live stand-in record that only the width stub receives.
    fn misc_grf_features_assert_the_local_bit_and_add_the_file_width() {
        if crate::services_assert::isolate_test_check(
            "newgrf::tests::misc_grf_features_assert_the_local_bit_and_add_the_file_width",
            record_assertion,
        ) {
            return;
        }
        let mut shared = crate::test_tables::SHARED;
        shared.grf_file_traininfo_vehicle_width = traininfo_vehicle_width;
        let mut global = TEST_TABLE;
        global.misc_grf_features = misc_grf_features;
        global.shared = &raw const shared;
        // The record the installed stubs stand for: only the width stub receives its address.
        let record = 0_u8;
        // SAFETY: `record` is live for the test, the body neither forwards the pointer nor
        // reaches a `GRFFile` reader of `shared` but the width stub, which does not read it
        // (`GRFFileRef::of`'s stand-in case).
        let file = unsafe { GRFFileRef::of(&shared, (&raw const record).cast()) };
        let local = GrfMiscBits(1 << GrfMiscBit::TrainWidth32Pixels.0).0;
        let ambient = GrfMiscBits(1 << GrfMiscBit::AmbientSoundCallback.0).0;

        // A stored local bit fails the assertion, and the body goes on as the original's does.
        MISC_GRF_FEATURES.store(ambient | local, Ordering::Relaxed);
        TRAININFO_VEHICLE_WIDTH.store(29, Ordering::Relaxed);
        let value = get_global_variable(&global, 0x1E, Some(file));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 1);
        assert_eq!(value, Some(u32::from(ambient | local)));

        MISC_GRF_FEATURES.store(ambient, Ordering::Relaxed);
        assert_eq!(
            get_global_variable(&global, 0x1E, Some(file)),
            Some(u32::from(ambient))
        );
        TRAININFO_VEHICLE_WIDTH.store(32, Ordering::Relaxed);
        assert_eq!(
            get_global_variable(&global, 0x1E, Some(file)),
            Some(u32::from(ambient | local))
        );
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 1);
    }
}
