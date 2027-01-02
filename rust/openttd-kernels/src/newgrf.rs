/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf.h`: base for the `NewGRF` implementation, with `GetGlobalVariable`
//! (`newgrf/newgrf_act0_globalvar.cpp`) and `GetActiveCargoLabel` (`newgrf.cpp`).
//!
//! `GRFFile` and `GRFLoadedFeatures` are defined here and viewed in place by C++ through
//! their generated declarations, with `_grf_files`, `_loaded_newgrf_features` and
//! `_misc_grf_features`; `GRFFile`'s constructors, `GetParam`, `GetFileByGRFID` and
//! `GetFileByFilename` (`newgrf.cpp`) run here. Rust reaches a file's members through a
//! [`GRFFileRef`]. Every access holds the game-state mutex.
use crate::bitmath_func::{gb, sb};
use crate::cargo_registry::{Labels, get_cargo_type_by_label};
use crate::cargo_type::{CargoLabel, CargoType, MixedCargoType};
use crate::debug::{Bytes, debug};
use crate::economy_type::{INVALID_PRICE_MODIFIER, Price, PriceCategory};
use crate::game_state::GameState;
use crate::house::HouseSpec;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::math::clamp;
use crate::newgrf_airport::{AirportSpec, AirportTileSpec};
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::CanalCallbackMasks;
use crate::newgrf_config::GRFPalette;
use crate::newgrf_engine::{TRAININFO_DEFAULT_VEHICLE_WIDTH, VEHICLEINFO_FULL_VEHICLE_WIDTH};
use crate::newgrf_object::ObjectSpec;
use crate::newgrf_roadstop::RoadStopSpec;
use crate::newgrf_station::StationSpec;
use crate::newgrf_text_type::LanguageMap;
use crate::rail::get_rail_type_info;
use crate::rail_type::{RailType, RailTypeLabel};
use crate::road_type::{RoadType, RoadTypeLabel};
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::SettingsProfile;
use crate::settings_type::settings_game;
use crate::tile_type::TILE_HEIGHT;
use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, convert_date_to_ymd, convert_ymd_to_date, is_leap_year,
};
use crate::timer_game_common::{calendar_date, calendar_date_fract, calendar_year};
use crate::timer_game_tick::tick_counter;
use crate::type_registry::{RailTypeLabels, RailTypeMap, RoadTypeLabels, RoadTypeMap};
use std::ptr::NonNull;

/// `CanalFeature`: list of different canal 'features'. Each feature gets an entry in the canal
/// spritegroup table.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CanalFeature(u8);
crate::enum_type::impl_underlying!(CanalFeature, u8);
impl CanalFeature {
    /// `CF_WATERSLOPE`.
    pub const CF_WATERSLOPE: Self = Self(0);
    /// `CF_LOCKS`.
    pub const CF_LOCKS: Self = Self(1);
    /// `CF_DIKES`.
    pub const CF_DIKES: Self = Self(2);
    /// `CF_RIVER_SLOPE`.
    pub const CF_RIVER_SLOPE: Self = Self(5);
    /// `CF_RIVER_EDGE`.
    pub const CF_RIVER_EDGE: Self = Self(6);
    /// `CF_BUOY`.
    pub const CF_BUOY: Self = Self(8);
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
impl GrfMiscBit {
    /// `DesertPavedRoads`.
    pub const DesertPavedRoads: Self = Self(1);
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
crate::base_bitset_type::impl_enum_bitset!(
    GrfMiscBits, GrfMiscBit, u8;
    from_element, test, set_mut, reset_mut
);
impl GrfMiscBits {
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

crate::base_bitset_type::impl_enum_bitset!(
    GrfSpecFeatures, GrfSpecFeature, u32;
    EMPTY, test, set_mut
);
impl GrfSpecFeatures {
    /// `BaseBitSet::Set(other)`: set every feature of `other`.
    pub const fn set_all(&mut self, other: Self) {
        self.0 |= other.0;
    }
    /// `EnumBitSet(std::initializer_list<const Tenum>)`.
    #[must_use]
    pub const fn from_elements(elements: &[GrfSpecFeature]) -> Self {
        let mut set = Self::EMPTY;
        let mut index = 0;
        while index < elements.len() {
            set.set(elements[index]);
            index += 1;
        }
        set
    }
}
impl std::ops::BitOr for GrfSpecFeatures {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}
impl std::ops::BitAnd for GrfSpecFeatures {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

/// `INVALID_GRFID`.
pub const INVALID_GRFID: u32 = 0xFFFF_FFFF;

/// `CF_END`, as an array length.
pub(crate) const NUM_CANAL_FEATURES: usize = CanalFeature::CF_END.0 as usize;
/// `NUM_CARGO`, as an array length.
const NUM_CARGO: usize = CargoType::NUM_CARGO.base() as usize;
/// `RAILTYPE_END`, as an array length.
const RAILTYPE_END: usize = RailType::RAILTYPE_END.to_underlying() as usize;
/// `ROADTYPE_END`, as an array length.
const ROADTYPE_END: usize = RoadType::ROADTYPE_END.to_underlying() as usize;
/// `PR_END`, as an array length.
const PR_END: usize = Price::PR_END.to_underlying() as usize;

crate::abi::shared_records! {
    fn abi_record;
    /// `CanalProperties`: canal properties local to the `NewGRF`.
    #[derive(Clone, Copy, Debug)]
    "CanalProperties" ["newgrf_file"] => pub struct CanalProperties {
        /// Bitmask of canal callbacks that have to be called.
        pub callback_mask: CanalCallbackMasks => "CanalCallbackMasks",
        /// Flags controlling display.
        pub flags: u8,
    }
    /// An entry of `GRFFile::badge_map`, the original's `std::unordered_map<uint16_t,
    /// BadgeID>`: the file's local badge ID and its global ID.
    #[derive(Clone, Copy, Debug)]
    "GRFFileBadgeMapping" ["newgrf_file"] => pub struct GRFFileBadgeMapping {
        /// The local ID.
        pub first: u16,
        /// The global ID.
        pub second: BadgeID => "BadgeID",
    }
    /// An entry of `GRFFile::language_map`, the original's `std::unordered_map<uint8_t,
    /// LanguageMap>`: a `NewGRF` language ID and its mappings.
    #[derive(Debug)]
    "GRFFileLanguageMapping" ["newgrf_file"] => pub struct GRFFileLanguageMapping {
        /// The `NewGRF` language ID.
        pub first: u8,
        /// The language's mappings.
        pub second: LanguageMap => "LanguageMap",
    }
    /// `GRFFile`: dynamic data of a loaded `NewGRF`.
    ///
    /// `badge_map` and `language_map` hold the original's unordered maps as vectors sorted by
    /// key, found by binary search: nothing iterates either map. The six spec vectors own
    /// their C++ specs as the original's `std::unique_ptr`s do, through the shared table's
    /// `*_spec_new` and `*_spec_delete`; the record has no `Drop` of its own, so the owner
    /// of a vector of files deletes their specs before it drops them ([`grf_files_clear`]).
    #[derive(Debug)]
    "GRFFile" ["newgrf_file"] => pub struct GRFFile {
        /// The file's name, as its config names it.
        pub filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// The file's GRF ID.
        pub grfid: u32,
        /// The file's GRF version.
        pub grf_version: u8,
        /// The first sound ID of the file's sounds.
        pub sound_offset: u32 => "uint",
        /// The number of the file's sounds.
        pub num_sounds: u16,
        /// The file's station specs, by local ID.
        pub stations: NativeVec<*mut StationSpec> => "RustVector<StationSpec *>",
        /// The file's house specs, by local ID.
        pub housespec: NativeVec<*mut HouseSpec> => "RustVector<HouseSpec *>",
        /// The file's object specs, by local ID.
        pub objectspec: NativeVec<*mut ObjectSpec> => "RustVector<ObjectSpec *>",
        /// The file's airport specs, by local ID.
        pub airportspec: NativeVec<*mut AirportSpec> => "RustVector<AirportSpec *>",
        /// The file's airport tile specs, by local ID.
        pub airtspec: NativeVec<*mut AirportTileSpec> => "RustVector<AirportTileSpec *>",
        /// The file's road stop specs, by local ID.
        pub roadstops: NativeVec<*mut RoadStopSpec> => "RustVector<RoadStopSpec *>",
        /// The file's parameters.
        pub param: NativeVec<u32> => "RustVector<uint32_t>",
        /// Cargo translation table (local ID -> label)
        pub cargo_list: NativeVec<CargoLabel> => "RustVector<CargoLabel>",
        /// Inverse cargo translation table (`CargoType` -> local ID)
        pub cargo_map: [u8; NUM_CARGO] => "std::array<uint8_t, NUM_CARGO>",
        /// Badge translation table (local index -> global index)
        pub badge_list: NativeVec<BadgeID> => "RustVector<BadgeID>",
        /// Badge translation table (local ID -> global index), sorted by local ID
        pub badge_map: NativeVec<GRFFileBadgeMapping> => "RustVector<GRFFileBadgeMapping>",
        /// Railtype translation table
        pub railtype_list: NativeVec<RailTypeLabel> => "RustVector<RailTypeLabel>",
        /// Inverse railtype translation table
        pub railtype_map: [RailType; RAILTYPE_END] => "std::array<RailType, RAILTYPE_END>",
        /// Roadtype translation table (road)
        pub roadtype_list: NativeVec<RoadTypeLabel> => "RustVector<RoadTypeLabel>",
        /// Inverse roadtype translation table (road)
        pub roadtype_map: [RoadType; ROADTYPE_END] => "std::array<RoadType, ROADTYPE_END>",
        /// Roadtype translation table (tram)
        pub tramtype_list: NativeVec<RoadTypeLabel> => "RustVector<RoadTypeLabel>",
        /// Inverse roadtype translation table (tram)
        pub tramtype_map: [RoadType; ROADTYPE_END] => "std::array<RoadType, ROADTYPE_END>",
        /// Canal properties as set by this `NewGRF`
        pub canal_local_properties: [CanalProperties; NUM_CANAL_FEATURES] => "std::array<CanalProperties, CF_END>",
        /// Mappings related to the languages.
        pub language_map: NativeVec<GRFFileLanguageMapping> => "RustVector<GRFFileLanguageMapping>",
        /// Vertical offset for drawing train images in depot GUI and vehicle details
        pub traininfo_vehicle_pitch: i32 => "int",
        /// Width (in pixels) of a 8/8 train vehicle in depot GUI and vehicle details
        pub traininfo_vehicle_width: u32 => "uint",
        /// Set if cargo types have been created but a cargo list has not been installed
        pub cargo_list_is_fallback: bool,
        /// Bitset of `GrfSpecFeature` the grf uses
        pub grf_features: GrfSpecFeatures => "GrfSpecFeatures",
        /// Price base multipliers as set by the grf.
        pub price_base_multipliers: [i8; PR_END] => "PriceMultipliers",
    }
    /// `GetAllGRFFiles()`'s `std::span<const GRFFile>`: the files and their number.
    #[derive(Debug)]
    "OpenTTDGRFFiles" ["newgrf_file"] => pub struct GRFFiles {
        /// The first file.
        pub data: *const GRFFile => "const GRFFile *",
        /// The number of files.
        pub size: usize,
    }
    /// `GRFLoadedFeatures`.
    #[derive(Debug)]
    "GRFLoadedFeatures" ["newgrf_file"] => pub struct GRFLoadedFeatures {
        /// Set if any vehicle is loaded which uses 2cc (two company colours).
        pub has_2cc: bool,
        /// Bitmask of `LiveryScheme` used by the defined engines.
        pub used_liveries: u64,
        /// In which way shore sprites were replaced.
        pub shore: ShoreReplacement => "ShoreReplacement",
        /// In which way tram depots were replaced.
        pub tram: TramReplacement => "TramReplacement",
    }
}

impl GRFFile {
    /// `GRFFile()`: every member value-initialised.
    pub(crate) const fn new() -> Self {
        Self {
            filename: NativeVec::new(),
            grfid: 0,
            grf_version: 0,
            sound_offset: 0,
            num_sounds: 0,
            stations: NativeVec::new(),
            housespec: NativeVec::new(),
            objectspec: NativeVec::new(),
            airportspec: NativeVec::new(),
            airtspec: NativeVec::new(),
            roadstops: NativeVec::new(),
            param: NativeVec::new(),
            cargo_list: NativeVec::new(),
            cargo_map: [0; NUM_CARGO],
            badge_list: NativeVec::new(),
            badge_map: NativeVec::new(),
            railtype_list: NativeVec::new(),
            railtype_map: [RailType::from_underlying(0); RAILTYPE_END],
            roadtype_list: NativeVec::new(),
            roadtype_map: [RoadType::from_underlying(0); ROADTYPE_END],
            tramtype_list: NativeVec::new(),
            tramtype_map: [RoadType::from_underlying(0); ROADTYPE_END],
            canal_local_properties: [CanalProperties {
                callback_mask: CanalCallbackMasks::from_base(0),
                flags: 0,
            }; NUM_CANAL_FEATURES],
            language_map: NativeVec::new(),
            traininfo_vehicle_pitch: 0,
            traininfo_vehicle_width: 0,
            cargo_list_is_fallback: false,
            grf_features: GrfSpecFeatures::EMPTY,
            price_base_multipliers: [0; PR_END],
        }
    }

    /// `GRFFile(const GRFConfig &config)`: copy name, grfid and parameters from the config's
    /// `filename`, `ident.grfid` and `param`.
    pub(crate) fn from_config(filename: Vec<u8>, grfid: u32, param: &[u32]) -> Self {
        let mut file = Self::new();
        file.filename = NativeVec::from_vec(filename);
        file.grfid = grfid;

        // Initialise local settings to defaults
        file.traininfo_vehicle_pitch = 0;
        file.traininfo_vehicle_width = TRAININFO_DEFAULT_VEHICLE_WIDTH;

        // Mark price_base_multipliers as 'not set'
        file.price_base_multipliers.fill(INVALID_PRICE_MODIFIER);

        // Initialise rail type map with default rail types
        file.railtype_map.fill(RailType::INVALID_RAILTYPE);
        file.railtype_map[0] = RailType::RAILTYPE_RAIL;
        file.railtype_map[1] = RailType::RAILTYPE_ELECTRIC;
        file.railtype_map[2] = RailType::RAILTYPE_MONO;
        file.railtype_map[3] = RailType::RAILTYPE_MAGLEV;

        // Initialise road type map with default road types
        file.roadtype_map.fill(RoadType::INVALID_ROADTYPE);
        file.roadtype_map[0] = RoadType::ROADTYPE_ROAD;

        // Initialise tram type map with default tram types
        file.tramtype_map.fill(RoadType::INVALID_ROADTYPE);
        file.tramtype_map[0] = RoadType::ROADTYPE_TRAM;

        // Copy the initial parameter list
        file.param = NativeVec::from_vec(param.to_vec());
        file
    }
}

impl Default for GRFFile {
    fn default() -> Self {
        Self::new()
    }
}

/// `_grf_files`: list of all loaded GRF files. Specs and resolvers keep pointers into it, so
/// only [`init_new_grf_file`]'s `push` within the reserved capacity adds to it, and a borrow of
/// the vector ends before any call that could reach a file.
static GRF_FILES: GameState<GRFFileVector> = GameState::new(Vec::new());

/// `std::vector<GRFFile>`, the type of the original's process-wide `_grf_files`: the files'
/// one store, not a scratch container.
type GRFFileVector = Vec<GRFFile>;

/// The base and length of `_grf_files`.
#[expect(unsafe_code, reason = "reads the serialized vector's base and length")]
fn grf_files() -> (*mut GRFFile, usize) {
    // SAFETY: The game-state mutex is held; the borrow ends with this statement.
    let files = unsafe { &mut *GRF_FILES.get() };
    (files.as_mut_ptr(), files.len())
}

/// `_grf_files.size()`.
pub(crate) fn grf_files_size() -> usize {
    grf_files().1
}

/// `&_grf_files[index]`, for an `index` below [`grf_files_size`].
pub(crate) fn grf_file_at(index: usize) -> *mut GRFFile {
    grf_files().0.wrapping_add(index)
}

/// `GetFileByGRFID`: obtain a `NewGRF` file by its grfID, or null.
#[expect(unsafe_code, reason = "a load of each live file's grfid")]
pub(crate) fn get_file_by_grfid(grfid: u32) -> *mut GRFFile {
    let (files, len) = grf_files();
    for index in 0..len {
        let file = files.wrapping_add(index);
        if crate::raw_field::read_field!(file, grfid) == grfid {
            return file;
        }
    }
    std::ptr::null_mut()
}

/// `LanguageMap::GetLanguageMap`: get the language map associated with a given `NewGRF` and
/// language, or null. The map is live until the loader next resets or adds to its file's
/// `language_map`.
#[expect(
    unsafe_code,
    reason = "a borrow of a live file's language map for one lookup"
)]
pub(crate) fn get_language_map(grfid: u32, language_id: u8) -> *const LanguageMap {
    // LanguageID "MAX_LANG", i.e. 7F is any. This language can't have a gender/case mapping,
    // but has to be handled gracefully.
    let grffile = get_file_by_grfid(grfid);
    if grffile.is_null() {
        return std::ptr::null();
    }

    // SAFETY: The file is live, and the borrow ends with the lookup, which makes no call.
    let map = unsafe { &*std::ptr::addr_of!((*grffile).language_map) };
    map.binary_search_by_key(&language_id, |entry| entry.first)
        .map_or(std::ptr::null(), |found| {
            std::ptr::from_ref(&map[found].second)
        })
}

/// `GetFileByFilename`: obtain a `NewGRF` file by its filename, or null.
#[expect(
    unsafe_code,
    reason = "a borrow of each live file's name for one comparison"
)]
pub(crate) fn get_file_by_filename(filename: &[u8]) -> *mut GRFFile {
    let (files, len) = grf_files();
    for index in 0..len {
        let file = files.wrapping_add(index);
        // SAFETY: The file is live, and the borrow ends with the comparison, which makes no
        // call.
        if unsafe { (*std::ptr::addr_of!((*file).filename)).as_slice() } == filename {
            return file;
        }
    }
    std::ptr::null_mut()
}

/// `_grf_files.emplace_back(file)`, within the reserved capacity, and the new file's address.
#[expect(unsafe_code, reason = "the serialized vector")]
pub(crate) fn grf_files_emplace_back(file: GRFFile) -> *mut GRFFile {
    // SAFETY: The game-state mutex is held, and the borrow ends with this body, which makes no
    // call.
    let files = unsafe { &mut *GRF_FILES.get() };
    let index = files.len();
    files.push(file);
    // The new file's address, formed without a reference to it or to the earlier files, whose
    // addresses specs keep.
    files.as_mut_ptr().wrapping_add(index)
}

/// `_grf_files.size() < _grf_files.capacity()`: whether a file can be added without moving the
/// others.
#[expect(unsafe_code, reason = "the serialized vector")]
pub(crate) fn grf_files_have_room() -> bool {
    // SAFETY: As `grf_files`.
    let files = unsafe { &*GRF_FILES.get() };
    files.len() < files.capacity()
}

/// `_grf_files.reserve(size)`.
#[expect(unsafe_code, reason = "the serialized vector")]
pub(crate) fn grf_files_reserve(size: usize) {
    // SAFETY: As `grf_files`.
    let files = unsafe { &mut *GRF_FILES.get() };
    files.reserve_exact(size.saturating_sub(files.len()));
}

/// `_grf_files.clear()`: each file's `std::unique_ptr` specs are deleted through the shared
/// table before the files are dropped.
#[expect(unsafe_code, reason = "the serialized vector")]
pub(crate) fn grf_files_clear(shared: &Shared) {
    let (files, len) = grf_files();
    for index in 0..len {
        // SAFETY: The file is live (`grf_files`), and only its handle reaches it.
        let file = unsafe { GRFFileRef::of(shared, files.wrapping_add(index)) };
        file.stations_clear();
        file.housespec_clear();
        file.objectspec_clear();
        file.airportspec_clear();
        file.airtspec_clear();
        file.roadstops_clear();
    }
    // SAFETY: As `grf_files`; no handle outlives the loop above.
    unsafe { &mut *GRF_FILES.get() }.clear();
}

/// `GetAllGRFFiles` for C++, valid until the loader next resets or adds a file.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_files() -> GRFFiles {
    let (data, size) = grf_files();
    GRFFiles { data, size }
}

/// `_loaded_newgrf_features`: indicates which are the newgrf features currently loaded ingame.
static LOADED_NEWGRF_FEATURES: GameState<GRFLoadedFeatures> = GameState::new(GRFLoadedFeatures {
    has_2cc: false,
    used_liveries: 0,
    shore: ShoreReplacement::SHORE_REPLACE_NONE,
    tram: TramReplacement::TRAMWAY_REPLACE_DEPOT_NONE,
});

/// The storage C++ aliases as `_loaded_newgrf_features`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_loaded_newgrf_features() -> *mut GRFLoadedFeatures {
    LOADED_NEWGRF_FEATURES.get()
}

/// `_misc_grf_features`: miscellaneous GRF features, set by Action 0x0D, parameter 0x9E.
static MISC_GRF_FEATURES: GameState<GrfMiscBits> = GameState::new(GrfMiscBits(0));

/// The storage C++ aliases as `_misc_grf_features`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_misc_grf_features() -> *mut GrfMiscBits {
    MISC_GRF_FEATURES.get()
}

/// `_misc_grf_features`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn misc_grf_features() -> GrfMiscBits {
    // SAFETY: The game-state mutex is held.
    unsafe { MISC_GRF_FEATURES.get().read() }
}

/// `_misc_grf_features = bits`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_misc_grf_features(bits: GrfMiscBits) {
    // SAFETY: The game-state mutex is held.
    unsafe { MISC_GRF_FEATURES.get().write(bits) }
}

/// `_loaded_newgrf_features.has_2CC`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
#[must_use]
pub fn has_2cc() -> bool {
    crate::raw_field::read_field!(LOADED_NEWGRF_FEATURES.get(), has_2cc)
}

/// `_loaded_newgrf_features.has_2CC = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_has_2cc(value: bool) {
    crate::raw_field::write_field!(LOADED_NEWGRF_FEATURES.get(), has_2cc, value);
}

/// `_loaded_newgrf_features.used_liveries`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
#[must_use]
pub fn used_liveries() -> u64 {
    crate::raw_field::read_field!(LOADED_NEWGRF_FEATURES.get(), used_liveries)
}

/// `_loaded_newgrf_features.used_liveries = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_used_liveries(value: u64) {
    crate::raw_field::write_field!(LOADED_NEWGRF_FEATURES.get(), used_liveries, value);
}

/// `_loaded_newgrf_features.shore`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn shore() -> ShoreReplacement {
    crate::raw_field::read_field!(LOADED_NEWGRF_FEATURES.get(), shore)
}

/// `_loaded_newgrf_features.shore = shore`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_shore(shore: ShoreReplacement) {
    crate::raw_field::write_field!(LOADED_NEWGRF_FEATURES.get(), shore, shore);
}

/// `_loaded_newgrf_features.tram`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn tram() -> TramReplacement {
    crate::raw_field::read_field!(LOADED_NEWGRF_FEATURES.get(), tram)
}

/// `_loaded_newgrf_features.tram = tram`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_tram(tram: TramReplacement) {
    crate::raw_field::write_field!(LOADED_NEWGRF_FEATURES.get(), tram, tram);
}

/// A `const GRFFile *` the original dereferences, with the shared table that allocates and
/// deletes its specs.
///
/// The records live in `_grf_files` ([`GRF_FILES`]) and are destroyed only by the loader's
/// reset ([`grf_files_clear`]), which runs during `NewGRF` loading, outside the game loop and
/// command execution. A handle is a call-time value: it is formed in the current entry from the
/// loader's current file, a spec's `grf_prop.grffile`, a resolver's `grffile` or a registry the
/// same reset clears (`_gcl`), is never stored, and neither it nor anything borrowed from it is
/// used after a call that can run that reset. A record or registry that keeps a file holds
/// `*const GRFFile`.
///
/// Each method loads or stores one member in place, or borrows one member for an operation
/// that makes no call: no method forms a reference to the whole record, which C++ reads in
/// place too.
#[derive(Clone, Copy, Debug)]
pub struct GRFFileRef<'a> {
    shared: &'a Shared,
    grffile: NonNull<GRFFile>,
}

/// The member `$field` of the handle's record, borrowed mutably for one operation that makes
/// no call.
macro_rules! member_mut {
    ($handle:expr, $field:ident) => {
        // SAFETY: The record is live for the handle's interval (the type's contract), and the
        // borrow of this one member ends with the caller's statement, which makes no call.
        unsafe { &mut *std::ptr::addr_of_mut!((*$handle.record()).$field) }
    };
}

/// The member `$field` of the handle's record, borrowed for one operation that makes no call.
macro_rules! member {
    ($handle:expr, $field:ident) => {
        // SAFETY: As `member_mut!`.
        unsafe { &*std::ptr::addr_of!((*$handle.record()).$field) }
    };
}

impl<'a> GRFFileRef<'a> {
    /// The shared table the handle carries.
    pub(crate) const fn shared(self) -> &'a Shared {
        self.shared
    }

    /// The record itself, for a service that takes the file.
    pub(crate) fn as_ptr(self) -> *const GRFFile {
        self.grffile.as_ptr()
    }

    /// The record, for a member load or store. The loader writes the file it is loading
    /// (`_cur_gps.grffile`, a `GRFFile *`).
    const fn record(self) -> *mut GRFFile {
        self.grffile.as_ptr()
    }
}

impl GRFFileRef<'_> {
    crate::raw_field::record_accessors! {
        self => self.record();
        /// `GRFFile::grfid`.
        @public both grfid, set_grfid: u32;
        both grf_version, set_grf_version: u8;
        /// `GRFFile::grf_features`: the bitset of `GrfSpecFeature` the file uses.
        get grf_features: GrfSpecFeatures;
        /// `GRFFile::cargo_list_is_fallback`: set if cargo types have been created but a cargo
        /// list has not been installed.
        both cargo_list_is_fallback, set_cargo_list_is_fallback: bool;
        both sound_offset, set_sound_offset: u32;
        both num_sounds, set_num_sounds: u16;
        /// `GRFFile::traininfo_vehicle_pitch`: vertical offset for drawing train images in depot
        /// GUI and vehicle details.
        both traininfo_vehicle_pitch, set_traininfo_vehicle_pitch: i32;
        /// `GRFFile::traininfo_vehicle_width`: width (in pixels) of a 8/8 train vehicle in depot
        /// GUI and vehicle details.
        both traininfo_vehicle_width, set_traininfo_vehicle_width: u32;
    }
}

#[expect(
    unsafe_code,
    reason = "the members of the live record the handle names, loaded, stored or borrowed in place"
)]
impl<'a> GRFFileRef<'a> {
    /// The handle of a file the original dereferences without a test.
    ///
    /// # Safety
    /// `grffile` is a live record, as the type states.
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
    pub(crate) unsafe fn new(shared: &'a Shared, grffile: *const GRFFile) -> Option<Self> {
        NonNull::new(grffile.cast_mut()).map(|grffile| Self { shared, grffile })
    }

    /// `GRFFile::filename`, borrowed from this handle.
    pub(crate) fn filename(&self) -> &[u8] {
        // SAFETY: The record is live for the handle's interval (the type's contract), nothing
        // writes a file's name after its construction, and the returned slice borrows the
        // handle.
        unsafe { (*std::ptr::addr_of!((*self.record()).filename)).as_slice() }
    }

    /// `std::size(GRFFile::badge_list)`.
    pub(crate) fn badge_list_size(self) -> usize {
        member!(self, badge_list).len()
    }

    /// `GRFFile::badge_list[index]`: the global ID of the file's local badge `index`.
    pub(crate) fn badge_list(self, index: usize) -> BadgeID {
        member!(self, badge_list)[index]
    }

    /// `GRFFile::badge_map.find(id)`: the badge the file's local ID maps to, if any.
    pub(crate) fn badge_map_find(self, id: u16) -> Option<BadgeID> {
        let map = member!(self, badge_map);
        map.binary_search_by_key(&id, |entry| entry.first)
            .ok()
            .map(|found| map[found].second)
    }

    /// `GRFFile::badge_list.clear()`.
    pub(crate) fn badge_list_clear(self) {
        member_mut!(self, badge_list).clear();
    }

    /// `GRFFile::badge_list.reserve(size)`.
    pub(crate) fn badge_list_reserve(self, size: usize) {
        member_mut!(self, badge_list).reserve(size);
    }

    /// `GRFFile::badge_list.push_back(index)`.
    pub(crate) fn badge_list_push_back(self, index: BadgeID) {
        member_mut!(self, badge_list).push(index);
    }

    /// `GRFFile::badge_map[id] = index`.
    pub(crate) fn set_badge_map(self, id: u16, index: BadgeID) {
        let map = member_mut!(self, badge_map);
        match map.binary_search_by_key(&id, |entry| entry.first) {
            Ok(found) => map[found].second = index,
            Err(at) => map.insert(
                at,
                GRFFileBadgeMapping {
                    first: id,
                    second: index,
                },
            ),
        }
    }

    /// Store `GRFFile::canal_local_properties[id].callback_mask`.
    pub(crate) fn set_canal_local_properties_callback_mask(
        self,
        id: usize,
        callback_mask: CanalCallbackMasks,
    ) {
        member_mut!(self, canal_local_properties)[id].callback_mask = callback_mask;
    }

    /// Store `GRFFile::canal_local_properties[id].flags`.
    pub(crate) fn set_canal_local_properties_flags(self, id: usize, flags: u8) {
        member_mut!(self, canal_local_properties)[id].flags = flags;
    }

    /// `GRFFile::canal_local_properties[id].callback_mask`.
    pub(crate) fn canal_local_properties_callback_mask(self, id: usize) -> CanalCallbackMasks {
        // SAFETY: The record is live for the handle's interval (the type's contract); the load
        // forms no reference.
        unsafe {
            std::ptr::addr_of!((*self.record()).canal_local_properties[id].callback_mask).read()
        }
    }

    /// `GRFFile::canal_local_properties[id].flags`.
    pub(crate) fn canal_local_properties_flags(self, id: usize) -> u8 {
        // SAFETY: As `canal_local_properties_callback_mask`.
        unsafe { std::ptr::addr_of!((*self.record()).canal_local_properties[id].flags).read() }
    }

    /// `GRFFile::price_base_multipliers[price]`.
    pub(crate) fn price_base_multipliers(self, price: Price) -> i8 {
        member!(self, price_base_multipliers)[usize::from(price.to_underlying())]
    }

    /// Store `GRFFile::price_base_multipliers[price]`.
    pub(crate) fn set_price_base_multipliers(self, price: Price, multiplier: i8) {
        member_mut!(self, price_base_multipliers)[usize::from(price.to_underlying())] = multiplier;
    }

    /// `&GRFFile::language_map[langid]`, which value-initialises a missing entry: the entry's
    /// address, live until the loader next changes the file's `language_map`.
    fn language_map_entry(self, langid: u8) -> *mut LanguageMap {
        let map = member_mut!(self, language_map);
        let at = match map.binary_search_by_key(&langid, |entry| entry.first) {
            Ok(found) => found,
            Err(at) => {
                map.insert(
                    at,
                    GRFFileLanguageMapping {
                        first: langid,
                        second: LanguageMap::default(),
                    },
                );
                at
            }
        };
        std::ptr::addr_of_mut!(map[at].second)
    }

    /// Store `GRFFile::language_map[langid].plural_form`, which creates the map's entry.
    pub(crate) fn set_language_map_plural_form(self, langid: u8, plural_form: i32) {
        let entry = self.language_map_entry(langid);
        crate::raw_field::write_field!(entry, plural_form, plural_form);
    }

    /// `GRFFile::language_map[langid].gender_map.push_back(map)`.
    pub(crate) fn language_map_gender_map_push_back(
        self,
        langid: u8,
        newgrf_id: u8,
        openttd_id: u8,
    ) {
        let entry = self.language_map_entry(langid);
        // SAFETY: The entry is live (`language_map_entry`), and the borrow of its one vector ends
        // with the push, which makes no call.
        unsafe { &mut *std::ptr::addr_of_mut!((*entry).gender_map) }.push(
            crate::newgrf_text_type::LanguageMapping {
                newgrf_id,
                openttd_id,
            },
        );
    }

    /// `GRFFile::language_map[langid].case_map.push_back(map)`.
    pub(crate) fn language_map_case_map_push_back(self, langid: u8, newgrf_id: u8, openttd_id: u8) {
        let entry = self.language_map_entry(langid);
        // SAFETY: As `language_map_gender_map_push_back`.
        unsafe { &mut *std::ptr::addr_of_mut!((*entry).case_map) }.push(
            crate::newgrf_text_type::LanguageMapping {
                newgrf_id,
                openttd_id,
            },
        );
    }

    /// `GRFFile::grf_features.Set(features)`: mark the features as used by the file.
    pub(crate) fn grf_features_set_all(self, features: GrfSpecFeatures) {
        member_mut!(self, grf_features).set_all(features);
    }

    /// `GRFFile::grf_features.Set(feature)`: mark the feature as used by the file.
    pub(crate) fn grf_features_set(self, feature: GrfSpecFeature) {
        member_mut!(self, grf_features).set(feature);
    }

    /// `GRFFile::cargo_map`: inverse cargo translation table (`CargoType` -> local ID).
    pub(crate) fn cargo_map(self, cargo: CargoType) -> u8 {
        member!(self, cargo_map)[usize::from(cargo.base())]
    }

    /// `GRFFile::cargo_list`: cargo translation table (local ID -> label), live until the
    /// next write to it.
    pub(crate) fn cargo_list(self) -> Labels {
        let list = member!(self, cargo_list);
        Labels {
            data: list.as_mut_ptr(),
            size: list.len(),
        }
    }

    /// `GRFFile::cargo_list.assign(labels.begin(), labels.end())`.
    pub(crate) fn cargo_list_assign(self, labels: Labels) {
        member_mut!(self, cargo_list).edit(|list| {
            list.clear();
            list.extend_from_slice(labels.as_slice());
        });
    }

    /// `GRFFile::cargo_list.resize(size, label)`.
    pub(crate) fn cargo_list_resize(self, size: usize, label: CargoLabel) {
        member_mut!(self, cargo_list).resize(size, label);
    }

    /// Store `GRFFile::cargo_list[id]`.
    pub(crate) fn set_cargo_list(self, id: u32, label: CargoLabel) {
        member_mut!(self, cargo_list)[id as usize] = label;
    }

    /// `GRFFile::cargo_map.fill(value)`.
    pub(crate) fn cargo_map_fill(self, value: u8) {
        member_mut!(self, cargo_map).fill(value);
    }

    /// Store `GRFFile::cargo_map[cargo]`.
    pub(crate) fn set_cargo_map(self, cargo: CargoType, value: u8) {
        member_mut!(self, cargo_map)[usize::from(cargo.base())] = value;
    }

    /// `GRFFile::cargo_list`, the table Action 0's cargo translation table loads.
    pub(crate) fn cargo_list_table(self) -> *mut NativeVec<CargoLabel> {
        // SAFETY: The record is live (the type's contract); no reference is formed.
        unsafe { std::ptr::addr_of_mut!((*self.record()).cargo_list) }
    }

    /// `GRFFile::railtype_list`, the table Action 0's rail type translation table loads.
    pub(crate) fn railtype_list_table(self) -> *mut NativeVec<RailTypeLabel> {
        // SAFETY: The record is live (the type's contract); no reference is formed.
        unsafe { std::ptr::addr_of_mut!((*self.record()).railtype_list) }
    }

    /// `GRFFile::roadtype_list`, the table Action 0's road type translation table loads.
    pub(crate) fn roadtype_list_table(self) -> *mut NativeVec<RoadTypeLabel> {
        // SAFETY: As `railtype_list_table`.
        unsafe { std::ptr::addr_of_mut!((*self.record()).roadtype_list) }
    }

    /// `GRFFile::tramtype_list`, the table Action 0's tram type translation table loads.
    pub(crate) fn tramtype_list_table(self) -> *mut NativeVec<RoadTypeLabel> {
        // SAFETY: As `railtype_list_table`.
        unsafe { std::ptr::addr_of_mut!((*self.record()).tramtype_list) }
    }

    /// `GRFFile::railtype_list`: railtype translation table, live until the next write to it.
    pub(crate) fn railtype_list(self) -> RailTypeLabels {
        let list = member!(self, railtype_list);
        RailTypeLabels {
            data: list.as_mut_ptr(),
            size: list.len(),
        }
    }

    /// `GRFFile::roadtype_list`: roadtype translation table (road), live until the next write
    /// to it.
    pub(crate) fn roadtype_list(self) -> RoadTypeLabels {
        let list = member!(self, roadtype_list);
        RoadTypeLabels {
            data: list.as_mut_ptr(),
            size: list.len(),
        }
    }

    /// `GRFFile::tramtype_list`: roadtype translation table (tram), live until the next write
    /// to it.
    pub(crate) fn tramtype_list(self) -> RoadTypeLabels {
        let list = member!(self, tramtype_list);
        RoadTypeLabels {
            data: list.as_mut_ptr(),
            size: list.len(),
        }
    }

    /// `GRFFile::railtype_map`: the file's rail type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn railtype_map(self) -> RailTypeMap {
        RailTypeMap {
            // SAFETY: The record is live (the type's contract); no reference is formed.
            data: unsafe { std::ptr::addr_of_mut!((*self.record()).railtype_map) }.cast(),
            size: RAILTYPE_END,
        }
    }

    /// `GRFFile::roadtype_map`: the file's road type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn roadtype_map(self) -> RoadTypeMap {
        RoadTypeMap {
            // SAFETY: As `railtype_map`.
            data: unsafe { std::ptr::addr_of_mut!((*self.record()).roadtype_map) }.cast(),
            size: ROADTYPE_END,
        }
    }

    /// `GRFFile::tramtype_map`: the file's tram type IDs, read and written in place. The loader
    /// writes the file it is loading.
    pub(crate) fn tramtype_map(self) -> RoadTypeMap {
        RoadTypeMap {
            // SAFETY: As `railtype_map`.
            data: unsafe { std::ptr::addr_of_mut!((*self.record()).tramtype_map) }.cast(),
            size: ROADTYPE_END,
        }
    }

    /// `GRFFile::GetParam`: get GRF Parameter with range checking.
    pub(crate) fn get_param(self, number: u32) -> u32 {
        // Note: We implicitly test for number < this->param.size() and return 0 for invalid
        // parameters. In fact this is the more important test, as param is zeroed anyway.
        let param = member!(self, param);
        if (number as usize) < param.len() {
            param[number as usize]
        } else {
            0
        }
    }

    /// `GRFFile::param.size()`.
    pub(crate) fn param_size(self) -> usize {
        member!(self, param).len()
    }

    /// `GRFFile::param.resize(size)`, filling with zeroes.
    pub(crate) fn param_resize(self, size: usize) {
        member_mut!(self, param).resize(size, 0);
    }

    /// Store `GRFFile::param[index]`.
    pub(crate) fn set_param(self, index: usize, value: u32) {
        member_mut!(self, param)[index] = value;
    }
}

/// The six spec vectors of a file, each owning its specs as the original's
/// `std::vector<std::unique_ptr<Spec>>` does: through the shared table's `new` and `delete`
/// leaves for the specs C++ defines, and as Rust boxes for the specs Rust defines
/// (`rust_box`): `HouseSpec`, `ObjectSpec`, `StationSpec` and `RoadStopSpec`.
/// `delete spec` of one spec vector: a Rust box, or a C++ spec through the shared table.
macro_rules! spec_delete {
    ($file:expr, rust_box, $spec:expr) => {
        // SAFETY: A non-null slot of a `rust_box` vector holds a box from its `make_unique`,
        // owned by that slot alone.
        drop(unsafe { Box::from_raw($spec) })
    };
    ($file:expr, $delete:ident, $spec:expr) => {
        ($file.shared.$delete)($spec)
    };
}

macro_rules! spec_vector {
    ($field:ident, $spec:ty, $name:literal, $size:ident, $resize:ident, $get:ident, $clear:ident,
     $shrink:ident, $replace:ident, $delete:tt) => {
        spec_vector!($field, $spec, $name, $size, $resize, $get, $clear, $replace, $delete);

        #[doc = concat!("`GRFFile::", stringify!($field), ".shrink_to_fit()`.")]
        pub(crate) fn $shrink(self) {
            member_mut!(self, $field).shrink_to_fit();
        }
    };
    ($field:ident, $spec:ty, $name:literal, $size:ident, $resize:ident, $get:ident, $clear:ident,
     $replace:ident, $delete:tt) => {
        #[doc = concat!("`GRFFile::", stringify!($field), ".size()`: the number of `", $name, "` slots of the file.")]
        pub(crate) fn $size(self) -> usize {
            member!(self, $field).len()
        }

        #[doc = concat!("`GRFFile::", stringify!($field), ".resize(size)`: new slots are null, and the specs of removed slots are deleted.")]
        pub(crate) fn $resize(self, size: usize) {
            let vector = member_mut!(self, $field);
            let removed: Vec<*mut $spec> = vector.get(size..).map_or_else(Vec::new, <[_]>::to_vec);
            vector.edit(|vector| vector.resize(size, std::ptr::null_mut()));
            for spec in removed {
                if !spec.is_null() {
                    spec_delete!(self, $delete, spec);
                }
            }
        }

        #[doc = concat!("`GRFFile::", stringify!($field), "[id].get()`: the `", $name, "` of local ID `id`, or null where none is defined.")]
        pub(crate) fn $get(self, id: usize) -> *mut $spec {
            member!(self, $field)[id]
        }

        #[doc = concat!("`GRFFile::", stringify!($field), ".clear()`: delete each `", $name, "` and empty the vector, keeping its storage.")]
        pub(crate) fn $clear(self) {
            let count = member!(self, $field).len();
            for index in 0..count {
                let spec = member!(self, $field)[index];
                if !spec.is_null() {
                    spec_delete!(self, $delete, spec);
                }
            }
            member_mut!(self, $field).clear();
        }

        #[doc = concat!("`GRFFile::", stringify!($field), "[id] = std::unique_ptr<", $name, ">(spec)`: store the new spec, then delete the old one, in `std::unique_ptr`'s assignment order.")]
        fn $replace(self, id: usize, spec: *mut $spec) -> *mut $spec {
            let old = std::mem::replace(&mut member_mut!(self, $field)[id], spec);
            if !old.is_null() {
                spec_delete!(self, $delete, old);
            }
            spec
        }
    };
}

#[expect(
    unsafe_code,
    reason = "the spec vectors of the live record the handle names, each borrowed in place for one operation"
)]
impl GRFFileRef<'_> {
    spec_vector!(
        airportspec,
        AirportSpec,
        "AirportSpec",
        airportspec_size,
        airportspec_resize,
        airportspec_get,
        airportspec_clear,
        airportspec_shrink_to_fit,
        airportspec_replace,
        rust_box
    );
    spec_vector!(
        airtspec,
        AirportTileSpec,
        "AirportTileSpec",
        airtspec_size,
        airtspec_resize,
        airtspec_get,
        airtspec_clear,
        airtspec_shrink_to_fit,
        airtspec_replace,
        rust_box
    );
    spec_vector!(
        housespec,
        HouseSpec,
        "HouseSpec",
        housespec_size,
        housespec_resize,
        housespec_get,
        housespec_clear,
        housespec_shrink_to_fit,
        housespec_replace,
        rust_box
    );
    spec_vector!(
        objectspec,
        ObjectSpec,
        "ObjectSpec",
        objectspec_size,
        objectspec_resize,
        objectspec_get,
        objectspec_clear,
        objectspec_shrink_to_fit,
        objectspec_replace,
        rust_box
    );
    spec_vector!(
        roadstops,
        RoadStopSpec,
        "RoadStopSpec",
        roadstops_size,
        roadstops_resize,
        roadstops_get,
        roadstops_clear,
        roadstops_replace,
        rust_box
    );
    spec_vector!(
        stations,
        StationSpec,
        "StationSpec",
        stations_size,
        stations_resize,
        stations_get,
        stations_clear,
        stations_replace,
        rust_box
    );
}

impl GRFFileRef<'_> {
    /// `GRFFile::airportspec[id] = std::make_unique<AirportSpec>(*source)`: define the
    /// `AirportSpec` of local ID `id` as a copy of `source`, and return it.
    pub(crate) fn airportspec_make_unique(
        self,
        id: usize,
        source: &AirportSpec,
    ) -> *mut AirportSpec {
        self.airportspec_replace(id, Box::into_raw(Box::new(source.clone())))
    }

    /// `GRFFile::airtspec[id] = std::make_unique<AirportTileSpec>(*source)`: define the
    /// `AirportTileSpec` of local ID `id` as a copy of `source`, and return it.
    pub(crate) fn airtspec_make_unique(
        self,
        id: usize,
        source: &AirportTileSpec,
    ) -> *mut AirportTileSpec {
        self.airtspec_replace(id, Box::into_raw(Box::new(source.clone())))
    }

    /// `GRFFile::housespec[id] = std::make_unique<HouseSpec>(*source)`: define the `HouseSpec`
    /// of local ID `id` as a copy of `source`, and return it.
    ///
    /// # Safety
    /// `source` is a live spec, read for the copy alone.
    #[expect(unsafe_code, reason = "copies the source spec")]
    pub(crate) unsafe fn housespec_make_unique(
        self,
        id: usize,
        source: *const HouseSpec,
    ) -> *mut HouseSpec {
        // SAFETY: The caller's contract.
        let spec = Box::into_raw(Box::new(unsafe { (*source).clone() }));
        self.housespec_replace(id, spec)
    }

    /// `GRFFile::objectspec[id] = std::make_unique<ObjectSpec>()`: the new spec.
    pub(crate) fn objectspec_make_unique(self, id: usize) -> *mut ObjectSpec {
        self.objectspec_replace(id, Box::into_raw(Box::new(ObjectSpec::DEFAULT)))
    }

    /// `GRFFile::roadstops[id] = std::make_unique<RoadStopSpec>()`: define the `RoadStopSpec`
    /// of local ID `id`, and return it.
    pub(crate) fn roadstops_make_unique(self, id: usize) -> *mut RoadStopSpec {
        self.roadstops_replace(id, Box::into_raw(Box::new(RoadStopSpec::DEFAULT)))
    }

    /// `GRFFile::stations[id] = std::make_unique<StationSpec>()`: define the `StationSpec` of
    /// local ID `id`, and return it.
    pub(crate) fn stations_make_unique(self, id: usize) -> *mut StationSpec {
        self.stations_replace(id, Box::into_raw(Box::new(StationSpec::DEFAULT)))
    }
}

/// `PriceBaseSpec`: describes properties of price bases.
#[derive(Clone, Copy)]
pub(crate) struct PriceBaseSpec {
    /// Default value at game start, before adding multipliers.
    pub(crate) start_price: i64,
    /// Price is affected by certain difficulty settings.
    pub(crate) category: PriceCategory,
    /// GRF Feature that decides whether price multipliers apply locally or globally, `GSF_END`
    /// if none.
    pub(crate) grf_feature: GrfSpecFeature,
    /// Fallback price multiplier for new prices but old grfs.
    pub(crate) fallback_price: Price,
}

/// `FinalisePriceBaseMultipliers`: decide whether price base multipliers of grfs shall apply
/// globally or only to the grf specifying them.
///
/// Source and target of an override may be one file (the third pass), so each member is
/// loaded or stored through a handle and never borrowed across two of them.
#[expect(unsafe_code, reason = "the handles of the loaded files")]
pub(crate) fn finalise_price_base_multipliers(shared: &Shared) {
    // SAFETY: Every index below `grf_files_size()` is a live file, and the loader adds or
    // removes none while this runs.
    let file = |index: usize| unsafe { GRFFileRef::of(shared, grf_file_at(index)) };
    let num_grfs = num_grfs();
    let at = |i: i32| file(i.cast_unsigned() as usize);

    // Evaluate grf overrides
    let mut grf_overrides: Vec<i32> = vec![-1; num_grfs.max(0).cast_unsigned() as usize];
    for i in 0..num_grfs {
        let Some(override_grfid) = crate::engine_loading::find_grf_id_override(at(i).grfid())
        else {
            continue;
        };
        let Some(dest) = (0..grf_files_size()).find(|&dest| file(dest).grfid() == override_grfid)
        else {
            continue;
        };
        let slot = i.cast_unsigned() as usize;
        grf_overrides[slot] = distance_as_int(dest);
        native_assert!(grf_overrides[slot] >= 0);
    }
    let target = |i: i32| grf_overrides[i.cast_unsigned() as usize];

    // Override features and price base multipliers of earlier loaded grfs
    for i in 0..num_grfs {
        if target(i) < 0 || target(i) >= i {
            continue;
        }
        let (source, dest) = (at(i), at(target(i)));
        let features = join_override_features(source, dest);
        for p in prices() {
            // No price defined -> nothing to do
            if !features.test(price_base_spec(p).grf_feature)
                || source.price_base_multipliers(p) == INVALID_PRICE_MODIFIER
            {
                continue;
            }
            debug!(
                grf,
                3,
                "'{}' overrides price base multiplier {} of '{}'",
                Bytes(source.filename()),
                p.to_underlying(),
                Bytes(dest.filename())
            );
            dest.set_price_base_multipliers(p, source.price_base_multipliers(p));
        }
    }

    // Propagate features and price base multipliers of afterwards loaded grfs, if none is
    // present yet
    for i in (0..num_grfs).rev() {
        if target(i) < 0 || target(i) <= i {
            continue;
        }
        let (source, dest) = (at(i), at(target(i)));
        let features = join_override_features(source, dest);
        for p in prices() {
            // Already a price defined -> nothing to do
            if !features.test(price_base_spec(p).grf_feature)
                || dest.price_base_multipliers(p) != INVALID_PRICE_MODIFIER
            {
                continue;
            }
            debug!(
                grf,
                3,
                "Price base multiplier {} from '{}' propagated to '{}'",
                p.to_underlying(),
                Bytes(source.filename()),
                Bytes(dest.filename())
            );
            dest.set_price_base_multipliers(p, source.price_base_multipliers(p));
        }
    }

    // The 'master grf' now have the correct multipliers. Assign them to the 'addon grfs' to
    // make everything consistent.
    for i in 0..num_grfs {
        if target(i) < 0 {
            continue;
        }
        let (source, dest) = (at(i), at(target(i)));
        let features = join_override_features(source, dest);
        for p in prices() {
            if !features.test(price_base_spec(p).grf_feature) {
                continue;
            }
            if source.price_base_multipliers(p) != dest.price_base_multipliers(p) {
                debug!(
                    grf,
                    3,
                    "Price base multiplier {} from '{}' propagated to '{}'",
                    p.to_underlying(),
                    Bytes(dest.filename()),
                    Bytes(source.filename())
                );
            }
            source.set_price_base_multipliers(p, dest.price_base_multipliers(p));
        }
    }

    // Apply fallback prices for grf version < 8
    for i in 0..grf_files_size() {
        apply_fallback_prices(file(i));
    }

    // Decide local/global scope of price base multipliers
    for i in 0..grf_files_size() {
        decide_price_scope(file(i));
    }
}

/// `FinalisePriceBaseMultipliers`' `int num_grfs = (uint)_grf_files.size()`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`int num_grfs = (uint)_grf_files.size()` (newgrf.cpp FinalisePriceBaseMultipliers)"
)]
fn num_grfs() -> i32 {
    (grf_files_size() as u32).cast_signed()
}

/// `FinalisePriceBaseMultipliers`' `static_cast<int>(std::ranges::distance(std::begin(_grf_files), dest))`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`static_cast<int>(std::ranges::distance(std::begin(_grf_files), dest))` (newgrf.cpp FinalisePriceBaseMultipliers)"
)]
fn distance_as_int(distance: usize) -> i32 {
    distance as i32
}

/// `PR_BEGIN` to `PR_END`, in order.
fn prices() -> impl Iterator<Item = Price> {
    (Price::PR_BEGIN.to_underlying()..Price::PR_END.to_underlying()).map(Price::from_underlying)
}

/// `_price_base_specs[p]`.
fn price_base_spec(p: Price) -> &'static PriceBaseSpec {
    &crate::table::pricebase::PRICE_BASE_SPECS[usize::from(p.to_underlying())]
}

/// `FinalisePriceBaseMultipliers`'s features of an override: the vehicle features of either
/// file, which both files gain.
fn join_override_features(source: GRFFileRef<'_>, dest: GRFFileRef<'_>) -> GrfSpecFeatures {
    // Features, to which '_grf_id_overrides' applies. Currently vehicle features only.
    let override_features = GrfSpecFeatures::from_elements(&[
        GrfSpecFeature::GSF_TRAINS,
        GrfSpecFeature::GSF_ROADVEHICLES,
        GrfSpecFeature::GSF_SHIPS,
        GrfSpecFeature::GSF_AIRCRAFT,
    ]);
    let features = (source.grf_features() | dest.grf_features()) & override_features;
    source.grf_features_set_all(features);
    dest.grf_features_set_all(features);
    features
}

/// `FinalisePriceBaseMultipliers`: apply fallback prices for grf version < 8. A fallback is
/// read as earlier prices of the same pass left it.
fn apply_fallback_prices(file: GRFFileRef<'_>) {
    if file.grf_version() >= 8 {
        return;
    }
    for p in prices() {
        let fallback_price = price_base_spec(p).fallback_price;
        if fallback_price != Price::INVALID_PRICE
            && file.price_base_multipliers(p) == INVALID_PRICE_MODIFIER
        {
            // No price multiplier has been set.
            // So copy the multiplier from the fallback price, maybe a multiplier was set
            // there.
            file.set_price_base_multipliers(p, file.price_base_multipliers(fallback_price));
        }
    }
}

/// `FinalisePriceBaseMultipliers`: decide local/global scope of price base multipliers.
fn decide_price_scope(file: GRFFileRef<'_>) {
    for p in prices() {
        if file.price_base_multipliers(p) == INVALID_PRICE_MODIFIER {
            // No multiplier was set; set it to a neutral value
            file.set_price_base_multipliers(p, 0);
        } else if !file.grf_features().test(price_base_spec(p).grf_feature) {
            // The grf does not define any objects of the feature, so it must be a difficulty
            // setting. Apply it globally
            debug!(
                grf,
                3,
                "'{}' sets global price base multiplier {}",
                Bytes(file.filename()),
                p.to_underlying()
            );
            crate::company::set_price_base_multiplier(p, i32::from(file.price_base_multipliers(p)));
            file.set_price_base_multipliers(p, 0);
        } else {
            debug!(
                grf,
                3,
                "'{}' sets local price base multiplier {}",
                Bytes(file.filename()),
                p.to_underlying()
            );
        }
    }
}

/// `HasGrfMiscBit`: check for grf miscellaneous bits.
pub(crate) fn has_grf_misc_bit(bit: GrfMiscBit) -> bool {
    misc_grf_features().test(bit)
}

/// `GetGlobalVariable`: the value of global variable `param`, or `None` where the original
/// returns false and leaves `*value` unwritten. Variables `0x0D`, `0x0E`, `0x1E` and `0x20`
/// dereference `grffile`, as the original does; `0x0D` reads its config, which is live while
/// the file is.
#[expect(
    unsafe_code,
    reason = "the current file's config (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Clamp's int overload over a uint product, the uint32_t stores and GB(TimerGameTick::counter, 0, 16) of GetGlobalVariable (newgrf/newgrf_act0_globalvar.cpp)"
)]
pub(crate) fn get_global_variable(
    shared: &Shared,
    param: u8,
    grffile: Option<GRFFileRef<'_>>,
) -> Option<u32> {
    let settings = settings_game();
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
        0x03 => u32::from(settings.game_creation.landscape.get().to_underlying()),

        // road traffic side, bit 4 clear=left, set=right
        0x06 => u32::from(settings.vehicle.road_side.get()) << 4,

        // date fraction
        0x09 => u32::from(calendar_date_fract()) * 885,

        // animation counter
        0x0A => gb(tick_counter() as u32, 0, 16),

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
            let config = crate::newgrf_config::get_grf_config(file().grfid(), u32::MAX);
            // SAFETY: The module's contract: the current file's config is live.
            u32::from(unsafe { (*config).palette } & GRFPalette::GRFP_USE_MASK.to_underlying())
        }

        // Y-offset for train sprites
        0x0E => file().traininfo_vehicle_pitch() as u32,

        // Rail track type cost factors
        0x0F => {
            let mut value = 0;
            let cost_multiplier = |rt| u32::from(get_rail_type_info(rt).cost_multiplier());
            sb(&mut value, 0, 8, cost_multiplier(RailType::RAILTYPE_RAIL)); // normal rail
            if settings.vehicle.disable_elrails.get() {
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
            let mut bits = misc_grf_features();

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
            let snowline = crate::snow_line::get_snow_line();
            if settings.game_creation.landscape.get() == LandscapeType::Arctic
                && snowline <= settings.construction.map_height_limit.get()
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
        0x21 => crate::rev::revision(shared).newgrf_version,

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

/// The [`CargoLabelChoice`] of a constant by its name in the original's tables: a `CT_` label or
/// an `MCT_` mixed cargo type.
macro_rules! cargo_label {
    (MCT_LIVESTOCK_FRUIT) => {
        $crate::newgrf::cargo_label!(@mixed MCT_LIVESTOCK_FRUIT)
    };
    (MCT_GRAIN_WHEAT_MAIZE) => {
        $crate::newgrf::cargo_label!(@mixed MCT_GRAIN_WHEAT_MAIZE)
    };
    (MCT_VALUABLES_GOLD_DIAMONDS) => {
        $crate::newgrf::cargo_label!(@mixed MCT_VALUABLES_GOLD_DIAMONDS)
    };
    (@mixed $cargo:ident) => {
        $crate::newgrf::CargoLabelChoice {
            value: $crate::cargo_type::MixedCargoType::$cargo.to_underlying() as u32,
            mixed: true,
        }
    };
    ($label:ident) => {
        $crate::newgrf::CargoLabelChoice {
            value: $crate::cargo_type::CargoLabel::$label.base(),
            mixed: false,
        }
    };
}
pub(crate) use cargo_label;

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

/// Test access to `_grf_files` and `_loaded_newgrf_features`.
#[cfg(test)]
pub(crate) mod testing {
    use super::{GRF_FILES, GRFFile};

    /// `_grf_files` holds a test's files until the guard drops, which restores the files
    /// before them.
    pub(crate) struct Files {
        previous: Vec<GRFFile>,
    }

    /// Leave `_loaded_newgrf_features` as `ResetNewGRFData` does, but with no livery used.
    pub(crate) fn reset_loaded_features() {
        super::set_has_2cc(false);
        super::set_used_liveries(0);
        super::set_shore(super::ShoreReplacement::SHORE_REPLACE_NONE);
        super::set_tram(super::TramReplacement::TRAMWAY_REPLACE_DEPOT_NONE);
    }

    /// Install `files` as `_grf_files`, with room for `capacity` files in all.
    #[expect(unsafe_code, reason = "the serialized test vector")]
    pub(crate) fn install(files: Vec<GRFFile>, capacity: usize) -> Files {
        let mut files = files;
        files.reserve_exact(capacity.saturating_sub(files.len()));
        // SAFETY: The lock serializes the tests that reach the vector, and no borrow of it is
        // live.
        let previous = std::mem::replace(unsafe { &mut *GRF_FILES.get() }, files);
        Files { previous }
    }

    impl Drop for Files {
        #[expect(unsafe_code, reason = "the serialized test vector")]
        fn drop(&mut self) {
            // SAFETY: As `install`; the test's files hold no spec.
            drop(std::mem::replace(
                unsafe { &mut *GRF_FILES.get() },
                std::mem::take(&mut self.previous),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GRFFile, GRFFileRef, GrfMiscBit, GrfMiscBits, get_global_variable, set_misc_grf_features,
    };

    /// `newgrf/newgrf_act0_globalvar.cpp`'s variable `0x1E` asserts that the stored bits lack
    /// `TrainWidth32Pixels` and then sets it only for a file of the full width, 32.
    #[test]
    #[expect(unsafe_code, reason = "a live record the test owns")]
    fn misc_grf_features_assert_the_local_bit_and_add_the_file_width() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let shared = crate::test_tables::SHARED;
        let record = GRFFile::new();
        // SAFETY: `record` is live for the test, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(&shared, &raw const record) };
        let local = GrfMiscBits(1 << GrfMiscBit::TrainWidth32Pixels.0).0;
        let ambient = GrfMiscBits(1 << GrfMiscBit::AmbientSoundCallback.0).0;

        // A stored local bit fails the assertion, and the body goes on as the original's does.
        set_misc_grf_features(GrfMiscBits(ambient | local));
        file.set_traininfo_vehicle_width(29);
        let value = get_global_variable(&shared, 0x1E, Some(file));
        assert_eq!(crate::services_assert::failure_count(), 1);
        assert_eq!(value, Some(u32::from(ambient | local)));

        set_misc_grf_features(GrfMiscBits(ambient));
        assert_eq!(
            get_global_variable(&shared, 0x1E, Some(file)),
            Some(u32::from(ambient))
        );
        file.set_traininfo_vehicle_width(32);
        assert_eq!(
            get_global_variable(&shared, 0x1E, Some(file)),
            Some(u32::from(ambient | local))
        );
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    /// Variable `0x0D`, the TTD version: the use bit of the palette of the current file's
    /// config, which `GetGRFConfig` finds by the file's GRF ID among the current configs.
    #[test]
    #[expect(unsafe_code, reason = "a live record the test owns")]
    fn ttd_version_reads_the_palette_of_the_files_config() {
        use crate::newgrf_config::{
            GRFConfig, GRFPalette, append_to_grf_config_list, clear_grf_config_list, grfconfig,
            new_config,
        };
        let shared = crate::test_tables::SHARED;
        let mut record = GRFFile::new();
        record.grfid = 0x0D0D_0D0D;
        // SAFETY: `record` is live for the test, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(&shared, &raw const record) };
        let config = |grfid: u32, palette: u8| {
            let mut c = GRFConfig::new(crate::industrytype::NativeVec::new());
            c.ident.grfid = grfid;
            c.palette = palette;
            new_config(c)
        };
        let windows = GRFPalette::GRFP_USE_WINDOWS.to_underlying();
        let dos_grf = GRFPalette::GRFP_GRF_DOS.to_underlying();
        // Another file's Windows config comes first; the file's own says DOS in its NewGRF
        // bits but uses Windows, then the reverse.
        append_to_grf_config_list(grfconfig(), config(0x0E0E_0E0E, windows));
        append_to_grf_config_list(grfconfig(), config(record.grfid, dos_grf | windows));
        assert_eq!(get_global_variable(&shared, 0x0D, Some(file)), Some(1));
        clear_grf_config_list(grfconfig());
        append_to_grf_config_list(grfconfig(), config(0x0E0E_0E0E, windows));
        append_to_grf_config_list(
            grfconfig(),
            config(record.grfid, GRFPalette::GRFP_GRF_WINDOWS.to_underlying()),
        );
        assert_eq!(get_global_variable(&shared, 0x0D, Some(file)), Some(0));
        clear_grf_config_list(grfconfig());
    }

    /// Helper: assert all global variable values for one `(version, climate, year)` point.
    #[expect(
        clippy::cast_sign_loss,
        reason = "OpenTTD 15.3 original formulas cast signed date/year/pitch to u32"
    )]
    fn assert_global_vars_at(
        shared: &crate::services::Services,
        file: GRFFileRef<'_>,
        version: u8,
        road_side: u8,
        climate: crate::landscape_type::LandscapeType,
        year: i32,
    ) {
        use crate::landscape_type::LandscapeType;
        use crate::openttd::GameMode;
        use crate::settings_type::SettingsProfile;
        use crate::timer_game_calendar::{
            CalendarTime, CalendarYear, convert_date_to_ymd, convert_ymd_to_date, is_leap_year,
        };
        use crate::timer_game_common::{set_calendar_date, set_calendar_month, set_calendar_year};

        let date = convert_ymd_to_date(CalendarYear::from_base(year), 2, 15);
        let ymd = convert_date_to_ymd(date);
        set_calendar_date(date);
        set_calendar_year(ymd.year);
        set_calendar_month(ymd.month);
        let doy = (date - convert_ymd_to_date(ymd.year, 0, 1)).base() as u32;
        let expected_00 = (date - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR)
            .base()
            .max(0) as u32;
        let expected_01 = (year.clamp(1920, 2090) - 1920) as u32;
        let expected_02 = u32::from(ymd.month)
            | ((u32::from(ymd.day) - 1) << 8)
            | if is_leap_year(ymd.year) { 1 << 15 } else { 0 }
            | (doy << 16);
        let expected_20 = if climate == LandscapeType::Arctic {
            if version >= 8 { 6 } else { 6 * 8 }
        } else {
            0xFF
        };
        let mut misc_bits = GrfMiscBits::from_element(GrfMiscBit::AmbientSoundCallback);
        misc_bits.set_all(GrfMiscBits::from_element(GrfMiscBit::TrainWidth32Pixels));
        let misc_features = u32::from(misc_bits.base());
        let rail_costs = if crate::settings_type::settings_game()
            .vehicle
            .disable_elrails
            .get()
        {
            0xDEF0_BC34
        } else {
            0xDEF0_7834
        };
        let cases: &[(u8, u32)] = &[
            (0x00, expected_00),
            (0x01, expected_01),
            (0x02, expected_02),
            (0x03, u32::from(climate.to_underlying())),
            (0x06, u32::from(road_side) << 4),
            (0x09, 7 * 885),
            (0x0A, 0xABCD),
            (0x0B, (2 << 24) | (6 << 20) | (1 << 16) | 0x0566),
            (0x0D, 1),
            (0x0E, (-2_i32) as u32),
            (0x0F, rail_costs),
            (0x11, 0),
            (0x12, u32::from(GameMode::GM_NORMAL.to_underlying())),
            (0x1A, u32::MAX),
            (0x1B, 0x3F),
            (0x1D, 1),
            (0x1E, misc_features),
            (0x20, expected_20),
            (0x21, 0x1503_0000),
            (0x22, u32::from(SettingsProfile::SP_CUSTOM.to_underlying())),
            (0x23, date.base() as u32),
            (0x24, year as u32),
        ];
        for &(var, expected) in cases {
            assert_eq!(
                get_global_variable(shared, var, Some(file)),
                Some(expected),
                "v={version} climate={climate:?} year={year} var={var:#x}"
            );
        }
        assert_eq!(get_global_variable(shared, 0xFF, Some(file)), None);
    }

    /// `GetGlobalVariable` (`newgrf_act0_globalvar.cpp`) across GRF v7/v8, all 4 climates,
    /// years 0..2400, snowline height clamping, rail cost multipliers with/without elrails,
    /// road side, revision `0x21` and unknown `0xFF`.
    #[test]
    #[expect(unsafe_code, reason = "a live GRFFile record owned by the test")]
    fn global_variables_match_original_across_versions_climates_and_years() {
        use crate::landscape_type::LandscapeType;
        use crate::newgrf_config::{
            GRFConfig, GRFPalette, append_to_grf_config_list, clear_grf_config_list, grfconfig,
            new_config,
        };
        use crate::openttd::GameMode;
        use crate::rev::RevisionVariables;
        use crate::services::ByteSpan;
        use crate::settings_type::settings_game;
        use crate::timer_game_common::set_calendar_date_fract;
        use crate::timer_game_tick::set_tick_counter;

        #[cfg(test)] // `tools/test-kernel-state.py` checks every thread_local!.
        thread_local! {
            static TEST_REV: RevisionVariables = const {
                RevisionVariables {
                    build_date: ByteSpan::EMPTY,
                    content_version: ByteSpan::EMPTY,
                    newgrf_version: 0x1503_0000,
                    revision: ByteSpan::EMPTY,
                    revision_hash: ByteSpan::EMPTY,
                    revision_modified: 0,
                    revision_year: ByteSpan::EMPTY,
                    revision_tagged: 0,
                }
            };
        }
        extern "C" fn test_revision() -> *const RevisionVariables {
            TEST_REV.with(std::ptr::from_ref)
        }

        crate::type_registry::reset_types();
        let shared = crate::services::Services {
            revision: test_revision,
            ..crate::test_tables::SHARED
        };
        let settings = settings_game();
        let saved = SavedGlobalVars::capture();
        let mut record = GRFFile::new();
        record.grfid = 0x474C_4F42;
        record.traininfo_vehicle_pitch = -2;
        record.traininfo_vehicle_width = 32;
        let mut cfg = GRFConfig::new(crate::industrytype::NativeVec::new());
        cfg.ident.grfid = record.grfid;
        cfg.palette = GRFPalette::GRFP_USE_WINDOWS.to_underlying();
        clear_grf_config_list(grfconfig());
        append_to_grf_config_list(grfconfig(), new_config(cfg));

        set_calendar_date_fract(7);
        set_tick_counter(0x1_ABCD);
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        set_misc_grf_features(GrfMiscBits::from_element(GrfMiscBit::AmbientSoundCallback));
        settings.construction.map_height_limit.set(15);
        settings.game_creation.snow_line_height.set(6);
        for (rt, cost) in [
            (crate::rail_type::RailType::RAILTYPE_RAIL, 0x1234_u16),
            (crate::rail_type::RailType::RAILTYPE_ELECTRIC, 0x5678),
            (crate::rail_type::RailType::RAILTYPE_MONO, 0x9ABC),
            (crate::rail_type::RailType::RAILTYPE_MAGLEV, 0xDEF0),
        ] {
            crate::type_registry::railtypes(rt).set_cost_multiplier(cost);
        }

        let climates = [
            LandscapeType::Temperate,
            LandscapeType::Arctic,
            LandscapeType::Tropic,
            LandscapeType::Toyland,
        ];
        for (vi, version) in [7_u8, 8].into_iter().enumerate() {
            let road_side = u8::try_from(vi).unwrap();
            record.grf_version = version;
            settings.vehicle.road_side.set(road_side);
            settings.vehicle.disable_elrails.set(vi == 1);
            // SAFETY: `record` lives for this loop and is not mutated during queries.
            let file = unsafe { GRFFileRef::of(&shared, &raw const record) };
            for climate in climates {
                settings.game_creation.landscape.set(climate);
                for year in [0_i32, 1900, 1920, 2000, 2090, 2400] {
                    assert_global_vars_at(&shared, file, version, road_side, climate, year);
                }
            }
        }
        // Arctic snowline above map_height_limit returns 0xFF ("no snow").
        settings.game_creation.landscape.set(LandscapeType::Arctic);
        settings.game_creation.snow_line_height.set(20);
        // SAFETY: `record` is live.
        let file = unsafe { GRFFileRef::of(&shared, &raw const record) };
        assert_eq!(get_global_variable(&shared, 0x20, Some(file)), Some(0xFF));

        clear_grf_config_list(grfconfig());
        saved.restore();
        crate::type_registry::reset_types();
    }

    /// Snapshot of settings and clocks mutated by `global_variables_match_original_*`.
    struct SavedGlobalVars {
        landscape: crate::landscape_type::LandscapeType,
        road_side: u8,
        disable_elrails: bool,
        map_height_limit: u8,
        date: crate::timer_game_calendar::CalendarDate,
        date_fract: u16,
        ticks: u64,
        mode: crate::openttd::GameMode,
        misc: GrfMiscBits,
        snow_line: u8,
        year: crate::timer_game_calendar::CalendarYear,
        month: u8,
    }
    impl SavedGlobalVars {
        fn capture() -> Self {
            let settings = crate::settings_type::settings_game();
            Self {
                landscape: settings.game_creation.landscape.get(),
                road_side: settings.vehicle.road_side.get(),
                disable_elrails: settings.vehicle.disable_elrails.get(),
                map_height_limit: settings.construction.map_height_limit.get(),
                date: crate::timer_game_common::calendar_date(),
                date_fract: crate::timer_game_common::calendar_date_fract(),
                ticks: crate::timer_game_tick::tick_counter(),
                mode: crate::session::game_mode(),
                misc: super::misc_grf_features(),
                snow_line: settings.game_creation.snow_line_height.get(),
                year: crate::timer_game_common::calendar_year(),
                month: crate::timer_game_common::calendar_month(),
            }
        }
        fn restore(self) {
            let settings = crate::settings_type::settings_game();
            settings.game_creation.landscape.set(self.landscape);
            settings.vehicle.road_side.set(self.road_side);
            settings.vehicle.disable_elrails.set(self.disable_elrails);
            settings
                .construction
                .map_height_limit
                .set(self.map_height_limit);
            crate::timer_game_common::set_calendar_date(self.date);
            crate::timer_game_common::set_calendar_date_fract(self.date_fract);
            crate::timer_game_tick::set_tick_counter(self.ticks);
            crate::session::set_game_mode(self.mode);
            set_misc_grf_features(self.misc);
            settings.game_creation.snow_line_height.set(self.snow_line);
            crate::timer_game_common::set_calendar_year(self.year);
            crate::timer_game_common::set_calendar_month(self.month);
        }
    }
}
