/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The `NewGRF` loader: `newgrf.cpp`'s `DisableGrf`,
//! `DisableStaticNewGRFInfluencingNonStaticNewGRFs`, `ClearTemporaryNewGRFData`, `GRFUnsafe`,
//! `ResetNewGRF`, `ResetNewGRFErrors`, `ResetNewGRFData`, `InvokeGrfActionHandler`,
//! `DecodeSpecialSprite`, `LoadNewGRFFileFromFile`, `LoadNewGRFFile`, `AfterLoadGRFs` and
//! `LoadNewGRF`; `newgrf/newgrf_internal.h`'s `GrfProcessingState` and `GRFLocation`; and the
//! loader's own actions: 6 (`CfgApply`), 7 and 9 (`InitializePatchFlags`, `GetParamVal`,
//! `SkipIf`), 8 (`ScanInfo`, `GRFInfo`), D (`ResetGRM`, `SafeParamSet`, `GetPatchVariable`,
//! `PerformGRM`, `ParamSet`), E (`SafeGRFInhibit`, `GRFInhibit`), 10 (`DefineGotoLabel`) and
//! A's `IsGRMReservedSprite`.
//!
//! [`CUR_GPS`] (`_cur_gps`) and the other statics are the original's process-wide statics.
//! C++'s `GrfProcessingState` in `newgrf_internal.h` is an inline view of `CUR_GPS`'s fields.
//! The game-state mutex serializes every entry, and no borrow of a static or of `CUR_GPS`
//! lives across a call into C++ or into a handler that can re-enter the loader: each body
//! reads a field again after such a call. The configs of `_grfconfig`, the files of
//! `_grf_files` and a sprite file the loader opens are live while the loader passes them to
//! a leaf, and every table the loader reads is process-lifetime.
use crate::bitmath_func::{gb, has_bit, set_bit};
use crate::cargo_type::{CargoLabel, CargoType, is_valid_cargo_type};
use crate::debug::{Bytes, debug, grf_msg};
use crate::engine_capabilities::{index, iterate_type};
use crate::engine_type::EngineMiscFlag;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_type::{FontSize, SpriteID};
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeTypes;
use crate::livery::LiveryScheme;
use crate::newgrf::{
    GRFFile, GRFFileRef, GrfLoadingStage, GrfMiscBit, GrfMiscBits, GrfSpecFeature, GrfSpecFeatures,
    ShoreReplacement, TramReplacement,
};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_config::{GRFConfig, GRFConfigFlag, GRFError, GRFPalette, GRFStatus};
use crate::newgrf_engine::{TRAININFO_DEFAULT_VEHICLE_WIDTH, VEHICLEINFO_FULL_VEHICLE_WIDTH};
use crate::newgrf_internal::MAX_SPRITEGROUP;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::road_type::{RoadTramType, RoadType, RoadTypeLabel};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::sprite_file_type::SpriteFile;
use crate::sprites::{
    SPR_2CCMAP_BASE, SPR_FLAT_GRASS_TILE, SPR_ORIGINALSHORE_START, SPR_ROAD_DEPOT, SPR_SHORE_BASE,
    SPR_SLOPES_BASE, SPR_TRAMWAY_DEPOT_NO_TRACK, SPR_TRAMWAY_DEPOT_WITH_TRACK,
};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_NEWGRF_ERROR_FORCEFULLY_DISABLED, STR_NEWGRF_ERROR_GRM_FAILED, STR_NEWGRF_ERROR_MSG_FATAL,
    STR_NEWGRF_ERROR_MULTIPLE_ACTION_8, STR_NEWGRF_ERROR_READ_BOUNDS,
    STR_NEWGRF_ERROR_STATIC_GRF_CAUSES_DESYNC, STR_NEWGRF_ERROR_TOO_MANY_NEWGRFS_LOADED,
    STR_NEWGRF_ERROR_UNEXPECTED_SPRITE, STR_NULL,
};
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_economy::EconomyYear;
use crate::vehicle_type::VehicleType;
use std::collections::BTreeMap;
use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};

/// `SEEK_SET` (`<cstdio>`), the origin `SpriteFile::SeekTo` takes.
const SEEK_SET: c_int = 0;
/// `SEEK_CUR` (`<cstdio>`).
const SEEK_CUR: c_int = 1;

/// `GrfProcessingState`: temporary data during loading of GRFs. The private `spritesets` is
/// [`SPRITESETS`], because C++ views this record's fields in place.
#[repr(C)]
pub struct GrfProcessingState {
    /* Global state */
    /// Current loading stage
    pub(crate) stage: GrfLoadingStage,
    /// First available `SpriteID` for loading realsprites.
    pub(crate) spriteid: SpriteID,

    /* Local state in the file */
    /// File of currently processed GRF file.
    pub(crate) file: *mut SpriteFile,
    /// Currently processed GRF file.
    pub(crate) grffile: *mut GRFFile,
    /// Config of the currently processed GRF file.
    pub(crate) grfconfig: *mut GRFConfig,
    /// Currently processed pseudo sprite number in the GRF.
    pub(crate) nfo_line: u32,

    /* Kind of return values when processing certain actions */
    /// Number of pseudo sprites to skip before processing the next one. (-1 to skip to end of
    /// file)
    pub(crate) skip_sprites: i32,

    /// Currently referenceable spritegroups
    pub(crate) spritegroups: [*const SpriteGroup; MAX_SPRITEGROUP as usize + 1],
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGrfProcessingState" ["grf_loading"] => GrfProcessingState {
        stage, spriteid, file, grffile, grfconfig, nfo_line, skip_sprites, spritegroups
    };
    "TemporarySpriteFile" ["grf_loading"] => TemporarySpriteFile { storage };
    "OpenTTDGrfLoadingServices" ["grf_loading"] => Services {
        action2, airport_classes, airports, cargo, clocks, engine, engines, finance,
        generic, global, houses, industry, object_classes, roadstop_classes,
        station_classes, stations, text, types,
        dup_sprite, get_container_version, get_grf_sprite_offset, get_pos, load_next_sprite,
        read_block, read_byte, read_dword, read_grf_sprite_offsets, read_word, seek_to,
        set_unicode_glyph, skip_bytes, skip_sprite_data,
        calc_grf_md5sum, close_temporary, exists, game_loop_pause, open_cached,
        open_temporary, update_newgrf_scan_status, user_error,
        display_opt, set_display_opt, set_tick_counter,
        add_badge_classes_to_configuration, bind_objects_to_classes, clean_spritegroups,
        industry_legend, initialize_sounds, linkstats_legend, reset_bridges, reset_currencies,
        reset_faces, reset_objects, set_object_entity_spec, sort_industries
    };
}

/// `_cur_gps`.
static CUR_GPS: GameState<GrfProcessingState> = GameState::new(GrfProcessingState {
    stage: GrfLoadingStage::GLS_FILESCAN,
    spriteid: 0,
    file: ptr::null_mut(),
    grffile: ptr::null_mut(),
    grfconfig: ptr::null_mut(),
    nfo_line: 0,
    skip_sprites: 0,
    spritegroups: [ptr::null(); MAX_SPRITEGROUP as usize + 1],
});

/// `GrfProcessingState::SpriteSet`: definition of a single Action1 spriteset.
#[derive(Clone, Copy)]
struct SpriteSet {
    /// `SpriteID` of the first sprite of the set.
    sprite: SpriteID,
    /// Number of sprites in the set.
    num_sprites: u32,
}

/// `GrfProcessingState::spritesets`: currently referenceable spritesets.
static SPRITESETS: GameState<
    [BTreeMap<u32, SpriteSet>; GrfSpecFeature::GSF_END.to_underlying() as usize],
> = GameState::new([const { BTreeMap::new() }; GrfSpecFeature::GSF_END.to_underlying() as usize]);

/// `_cur_gps`: the record's address, valid for the process.
pub(crate) fn cur_gps() -> *mut GrfProcessingState {
    CUR_GPS.get()
}

#[allow(
    unsafe_code,
    reason = "the serialized loader's statics (the module's contract)"
)]
impl GrfProcessingState {
    /// `ClearDataForNextFile`: clear temporary data before processing the next file in the
    /// current loading stage.
    pub(crate) fn clear_data_for_next_file() {
        // SAFETY: The module's contract; each borrow ends with its statement.
        unsafe {
            (*cur_gps()).nfo_line = 0;
            (*cur_gps()).skip_sprites = 0;

            for sets in &mut *SPRITESETS.get() {
                sets.clear();
            }

            (*cur_gps()).spritegroups = [ptr::null(); MAX_SPRITEGROUP as usize + 1];
        }
    }

    /// `AddSpriteSets`: records new spritesets. `feature` is the `GrfSpecFeature` the set is
    /// defined for, `first_sprite` the `SpriteID` of the first sprite in the set, `first_set`
    /// the first spriteset to define, `numsets` the number of sets to define and `numents`
    /// the number of sprites per set to define.
    pub(crate) fn add_sprite_sets(
        feature: GrfSpecFeature,
        first_sprite: SpriteID,
        first_set: u32,
        numsets: u32,
        numents: u32,
    ) {
        native_assert!(feature < GrfSpecFeature::GSF_END);
        for i in 0..numsets {
            // SAFETY: The module's contract; the borrow ends with the statement.
            let spritesets = unsafe { &mut *SPRITESETS.get() };
            let set = spritesets[usize::from(feature.to_underlying())]
                .entry(first_set.wrapping_add(i))
                .or_insert(SpriteSet {
                    sprite: 0,
                    num_sprites: 0,
                });
            set.sprite = first_sprite.wrapping_add(i.wrapping_mul(numents));
            set.num_sprites = numents;
        }
    }

    /// `HasValidSpriteSets`: check whether there are any valid spritesets for a feature.
    /// Spritesets with zero sprites are valid to allow callback-failures.
    pub(crate) fn has_valid_sprite_sets(feature: GrfSpecFeature) -> bool {
        native_assert!(feature < GrfSpecFeature::GSF_END);
        // SAFETY: The module's contract; the borrow ends with the statement.
        let spritesets = unsafe { &*SPRITESETS.get() };
        !spritesets[usize::from(feature.to_underlying())].is_empty()
    }

    /// `IsValidSpriteSet`: check whether a specific set is defined. Spritesets with zero
    /// sprites are valid to allow callback-failures.
    pub(crate) fn is_valid_sprite_set(feature: GrfSpecFeature, set: u32) -> bool {
        native_assert!(feature < GrfSpecFeature::GSF_END);
        // SAFETY: The module's contract; the borrow ends with the statement.
        let spritesets = unsafe { &*SPRITESETS.get() };
        spritesets[usize::from(feature.to_underlying())].contains_key(&set)
    }

    /// `GetSprite`: returns the first sprite of a spriteset.
    pub(crate) fn get_sprite(feature: GrfSpecFeature, set: u32) -> SpriteID {
        native_assert!(Self::is_valid_sprite_set(feature, set));
        // SAFETY: The module's contract; the borrow ends with the statement.
        let spritesets = unsafe { &*SPRITESETS.get() };
        spritesets[usize::from(feature.to_underlying())][&set].sprite
    }

    /// `GetNumEnts`: returns the number of sprites in a spriteset.
    pub(crate) fn get_num_ents(feature: GrfSpecFeature, set: u32) -> u32 {
        native_assert!(Self::is_valid_sprite_set(feature, set));
        // SAFETY: The module's contract; the borrow ends with the statement.
        let spritesets = unsafe { &*SPRITESETS.get() };
        spritesets[usize::from(feature.to_underlying())][&set].num_sprites
    }
}

/// `_cur_gps` for C++'s `GrfProcessingState` view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_execution() -> *mut GrfProcessingState {
    cur_gps()
}

/// [`GrfProcessingState::add_sprite_sets`] for C++'s view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_add_sets(
    feature: u8,
    first_sprite: SpriteID,
    first_set: u32,
    numsets: u32,
    numents: u32,
) {
    GrfProcessingState::add_sprite_sets(
        GrfSpecFeature::from_underlying(feature),
        first_sprite,
        first_set,
        numsets,
        numents,
    );
}

/// [`GrfProcessingState::has_valid_sprite_sets`] for C++'s view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_has_sets_abi(feature: u8) -> u8 {
    u8::from(GrfProcessingState::has_valid_sprite_sets(
        GrfSpecFeature::from_underlying(feature),
    ))
}

/// [`GrfProcessingState::is_valid_sprite_set`] for C++'s view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_has_set_abi(feature: u8, set: u32) -> u8 {
    u8::from(GrfProcessingState::is_valid_sprite_set(
        GrfSpecFeature::from_underlying(feature),
        set,
    ))
}

/// [`GrfProcessingState::get_sprite`] for C++'s view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_set_sprite(feature: u8, set: u32) -> SpriteID {
    GrfProcessingState::get_sprite(GrfSpecFeature::from_underlying(feature), set)
}

/// [`GrfProcessingState::get_num_ents`] for C++'s view.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_set_size(feature: u8, set: u32) -> u32 {
    GrfProcessingState::get_num_ents(GrfSpecFeature::from_underlying(feature), set)
}

/// `GRFLocation`: a GRF ID and a pseudo sprite number. The derived order is the original's
/// `operator <`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct GRFLocation {
    grfid: u32,
    nfoline: u32,
}

/// `GRFLabel` (`newgrf.h`).
#[derive(Clone, Copy)]
struct GRFLabel {
    label: u8,
    nfo_line: u32,
    pos: usize,
}

/// `GRFFile::labels` of each file, keyed by the file's address: `GRFFile` stays a C++ record
/// (#669), and only the loader reads its labels.
static LABELS: GameState<BTreeMap<usize, Vec<GRFLabel>>> = GameState::new(BTreeMap::new());

/// `_ttdpatch_flags`: 32 * 8 = 256 flags. Apparently `TTDPatch` uses this many..
static TTDPATCH_FLAGS: GameState<[u32; 8]> = GameState::new([0; 8]);

/// `_grm_engines`: contains the GRF ID of the owner of a vehicle if it has been reserved.
/// GRM for vehicles is only used if dynamic engine allocation is disabled, so 256 is the
/// number of original engines.
static GRM_ENGINES: GameState<[u32; 256]> = GameState::new([0; 256]);

/// `_grm_cargoes`: contains the GRF ID of the owner of a cargo if it has been reserved.
static GRM_CARGOES: GameState<[u32; CargoType::NUM_CARGO.base() as usize * 2]> =
    GameState::new([0; CargoType::NUM_CARGO.base() as usize * 2]);

/// `_grm_sprites`.
static GRM_SPRITES: GameState<BTreeMap<GRFLocation, (SpriteID, u16)>> =
    GameState::new(BTreeMap::new());

/// `_grf_line_to_action6_sprite_override`.
static GRF_LINE_TO_ACTION6_SPRITE_OVERRIDE: GameState<BTreeMap<GRFLocation, Vec<u8>>> =
    GameState::new(BTreeMap::new());

/// The loader table: the tables the loader's bodies reach, one leaf for each member of a
/// C++ record the loader reads or writes, and one for each C++ body it calls.
#[repr(C)]
pub struct Services {
    /// Action 2's table.
    pub(crate) action2: *const crate::newgrf_act2::Services,
    /// `AirportClass`'s table.
    airport_classes: *const crate::newgrf_class::Services<crate::station_cmd::AirportSpec>,
    /// The airport definitions' table.
    pub(crate) airports: *const crate::airport_definitions::Services,
    /// The cargo registry's table.
    cargo: *const crate::cargo_registry::Services,
    /// The clock table.
    clocks: &'static crate::timer_game_common::ClockServices,
    /// The engine loading table.
    pub(crate) engine: *const crate::engine_loading::Services,
    /// The engine table, for `SetYearEngineAgingStops`.
    engines: *const crate::engine::Services,
    /// The finance table, for `_networking`.
    finance: &'static crate::company::FinanceServices,
    /// The generic callbacks' table.
    generic: *const crate::newgrf_generic::Services,
    /// The global-variable table.
    pub(crate) global: *const crate::newgrf::Services,
    /// The house definitions' table.
    pub(crate) houses: *const crate::house_definition::Services,
    /// The industry definitions' table.
    pub(crate) industry: *const crate::industry::definitions::Services,
    /// `ObjectClass`'s table.
    object_classes: *const crate::newgrf_class::Services<crate::objects::ObjectSpec>,
    /// `RoadStopClass`'s table.
    roadstop_classes: *const crate::newgrf_class::Services<crate::station_cmd::RoadSpec>,
    /// `StationClass`'s table.
    station_classes: *const crate::newgrf_class::Services<crate::station_cmd::RailSpec>,
    /// The station definitions' table.
    pub(crate) stations: *const crate::station_definitions::Services,
    /// The `NewGRF` text table.
    pub(crate) text: *const crate::newgrf_text::Services,
    /// The type registry's table.
    pub(crate) types: *const crate::type_registry::Services,

    /// `DupSprite(old_spr, new_spr)` (`spritecache.cpp`).
    pub(crate) dup_sprite: extern "C" fn(SpriteID, SpriteID),
    /// `SpriteFile::GetContainerVersion`.
    pub(crate) get_container_version: extern "C" fn(*const SpriteFile) -> u8,
    /// `GetGRFSpriteOffset(id)` (`spritecache.cpp`).
    pub(crate) get_grf_sprite_offset: extern "C" fn(u32) -> usize,
    /// `SpriteFile::GetPos`.
    pub(crate) get_pos: extern "C" fn(*const SpriteFile) -> usize,
    /// `LoadNextSprite(load_index, file, file_sprite_id)` (`spritecache.cpp`).
    pub(crate) load_next_sprite: extern "C" fn(SpriteID, *mut SpriteFile, u32) -> bool,
    /// `SpriteFile::ReadBlock`.
    read_block: extern "C" fn(*mut SpriteFile, *mut u8, usize),
    /// `SpriteFile::ReadByte`.
    pub(crate) read_byte: extern "C" fn(*mut SpriteFile) -> u8,
    /// `SpriteFile::ReadDword`.
    pub(crate) read_dword: extern "C" fn(*mut SpriteFile) -> u32,
    /// `ReadGRFSpriteOffsets` (`spritecache.cpp`).
    read_grf_sprite_offsets: extern "C" fn(*mut SpriteFile),
    /// `SpriteFile::ReadWord`.
    pub(crate) read_word: extern "C" fn(*mut SpriteFile) -> u16,
    /// `SpriteFile::SeekTo`.
    seek_to: extern "C" fn(*mut SpriteFile, usize, c_int),
    /// `SetUnicodeGlyph(size, key, sprite)` (`fontcache/spritefontcache.cpp`).
    pub(crate) set_unicode_glyph: extern "C" fn(FontSize, u32, SpriteID),
    /// `SpriteFile::SkipBytes`.
    pub(crate) skip_bytes: extern "C" fn(*mut SpriteFile, usize),
    /// `SkipSpriteData` (`spritecache.cpp`).
    pub(crate) skip_sprite_data: extern "C" fn(*mut SpriteFile, u8, u16) -> bool,

    /// `CalcGRFMD5Sum(config, subdir)` (`newgrf_config.cpp`), which reads the file named
    /// `filename` and stores its digest in `*md5sum`: whether the sum was computed.
    calc_grf_md5sum:
        extern "C" fn(*const u8, usize, Subdirectory, *mut crate::md5::MD5Hash) -> bool,
    /// The destructor of the `std::optional<SpriteFile>` in `storage`, which `open_temporary`
    /// filled.
    close_temporary: extern "C" fn(*mut TemporarySpriteFile),
    /// `FioCheckFileExists(filename, subdir)` (`fileio.cpp`).
    exists: extern "C" fn(*const u8, usize, Subdirectory) -> bool,
    /// `VideoDriver::GetInstance()->GameLoopPause()` (`video/video_driver.cpp`).
    game_loop_pause: extern "C" fn(),
    /// `OpenCachedSpriteFile(filename, subdir, palette_remap)` (`spritecache.cpp`).
    open_cached: extern "C" fn(*const u8, usize, Subdirectory, bool) -> *mut SpriteFile,
    /// Construct a `std::optional<SpriteFile>` holding `SpriteFile(filename, subdir,
    /// palette_remap)` in the caller's `storage`: the file.
    open_temporary: extern "C" fn(
        *const u8,
        usize,
        Subdirectory,
        bool,
        *mut TemporarySpriteFile,
    ) -> *mut SpriteFile,
    /// `UpdateNewGRFScanStatus(num, name)` (`newgrf_gui.cpp`).
    update_newgrf_scan_status: extern "C" fn(u32, *const u8, usize),
    /// `UserError("{}", message)`, which does not return.
    user_error: extern "C" fn(*const u8, usize),

    /// `_display_opt`.
    display_opt: extern "C" fn() -> u8,
    /// Store `_display_opt`.
    set_display_opt: extern "C" fn(u8),
    /// Store `TimerGameTick::counter`.
    set_tick_counter: extern "C" fn(u64),

    /// `AddBadgeClassesToConfiguration` (`newgrf_badge_config.cpp`): the configuration of the
    /// badge windows, which retires with them (#3, phase 5).
    add_badge_classes_to_configuration: extern "C" fn(),
    /// `ObjectSpec::BindToClasses()` (`newgrf_object.cpp`), over `_object_specs`.
    bind_objects_to_classes: extern "C" fn(),
    /// `_spritegroup_pool.CleanPool()`.
    clean_spritegroups: extern "C" fn(),
    /// `BuildIndustriesLegend` (`smallmap_gui.cpp`).
    industry_legend: extern "C" fn(),
    /// `InitializeSoundPool` (`newgrf_sound.cpp`).
    initialize_sounds: extern "C" fn(),
    /// `BuildLinkStatsLegend` (`smallmap_gui.cpp`).
    linkstats_legend: extern "C" fn(),
    /// `ResetBridges` (`tunnelbridge_cmd.cpp`).
    reset_bridges: extern "C" fn(),
    /// `ResetCurrencies` (`currency.cpp`).
    reset_currencies: extern "C" fn(),
    /// `ResetFaces` (`newgrf_badge.cpp`'s neighbour `company_manager_face.h`).
    reset_faces: extern "C" fn(),
    /// `ResetObjects` (`newgrf_object.cpp`).
    reset_objects: extern "C" fn(),
    /// `_object_mngr.SetEntitySpec(std::move(*spec))` (`newgrf_object.cpp`), which moves the
    /// spec into `_object_specs` or, finding no free slot, leaves it unmoved.
    set_object_entity_spec: extern "C" fn(*mut crate::objects::ObjectSpec),
    /// `SortIndustryTypes` (`industry_gui.cpp`).
    sort_industries: extern "C" fn(),
}

/// Storage for the `std::optional<SpriteFile>` local of `LoadNewGRFFile`, which C++ checks
/// is large and aligned enough. Only `open_temporary` and `close_temporary` touch its bytes.
#[repr(C, align(16))]
pub struct TemporarySpriteFile {
    /// The optional's bytes.
    storage: [MaybeUninit<u8>; 1024],
}

impl Services {
    /// `FioCheckFileExists(filename, subdir)`.
    pub(crate) fn exists(&self, filename: &[u8], subdir: Subdirectory) -> bool {
        (self.exists)(filename.as_ptr(), filename.len(), subdir)
    }

    /// `CalcGRFMD5Sum(config, subdir)`: the file named by the config's filename is read and
    /// its digest stored in the config's `ident.md5sum`. Whether the sum was computed.
    #[expect(unsafe_code, reason = "a live config (the module's contract)")]
    pub(crate) fn calc_grf_md5sum(&self, config: *mut GRFConfig, subdir: Subdirectory) -> bool {
        // SAFETY: The module's contract: the config is live, and the leaf reads the name and
        // writes the digest, two fields that do not overlap, through their addresses.
        let (filename, md5sum) = unsafe {
            (
                (*config).filename.as_slice(),
                &raw mut (*config).ident.md5sum,
            )
        };
        (self.calc_grf_md5sum)(filename.as_ptr(), filename.len(), subdir, md5sum)
    }

    /// `UpdateNewGRFScanStatus(num, config->GetName())`.
    #[expect(unsafe_code, reason = "a live config (the module's contract)")]
    pub(crate) fn update_newgrf_scan_status(&self, num: u32, config: *const GRFConfig) {
        // SAFETY: The module's contract: the config is live, and the leaf copies the name
        // before it changes anything.
        let name = unsafe { &*config }.get_name();
        (self.update_newgrf_scan_status)(num, name.data, name.size);
    }

    /// `VideoDriver::GetInstance()->GameLoopPause()`.
    pub(crate) fn game_loop_pause(&self) {
        (self.game_loop_pause)();
    }

    /// The shared table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: The engine-loading table and its shared table are process-lifetime.
        unsafe { &*(*self.engine).shared }
    }

    /// Action 2's table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn action2(&self) -> &crate::newgrf_act2::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.action2 }
    }

    /// The object table, which `ObjectClass`'s table names.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime tables the loader table names"
    )]
    pub(crate) fn objects(&self) -> &crate::objects::ObjectServices {
        // SAFETY: The module's contract: the class table and the object table it names are
        // process-lifetime.
        unsafe { &*(*self.object_classes).object }
    }

    /// The engine loading table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn engine(&self) -> &crate::engine_loading::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.engine }
    }

    /// The global-variable table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn global(&self) -> &crate::newgrf::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.global }
    }

    /// The text table's leaves.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn text(&self) -> &crate::newgrf_text::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.text }
    }

    /// The type registry's table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn types(&self) -> &'static crate::type_registry::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.types }
    }

    /// The cargo registry's table.
    #[allow(
        unsafe_code,
        reason = "the process-lifetime table the loader table names"
    )]
    pub(crate) fn cargo(&self) -> &'static crate::cargo_registry::Services {
        // SAFETY: The module's contract: the table is process-lifetime.
        unsafe { &*self.cargo }
    }
}

/// `error->data = config->GetName()`. The error and the config are live, and the error may
/// be the config's own.
#[expect(
    unsafe_code,
    reason = "a live error and config (the module's contract)"
)]
fn set_data_to_name(error: *mut GRFError, config: *const GRFConfig) {
    // SAFETY: The module's contract: the name is copied before the error's data is written.
    let name = unsafe { (*config).get_name().bytes() }.to_vec();
    // SAFETY: As above.
    unsafe { (*error).data = NativeVec::from_vec(name) };
}

/// The bytes of `GRFConfig::filename`, which the caller reads before the config changes.
#[expect(unsafe_code, reason = "a live config (the module's contract)")]
fn filename_view(config: *const GRFConfig) -> ByteSpan {
    // SAFETY: The module's contract.
    ByteSpan::of(unsafe { &(*config).filename })
}

/// `_cur_gps.grfconfig`.
#[expect(unsafe_code, reason = "a field of `_cur_gps` (the module's contract)")]
pub(crate) fn cur_grfconfig() -> *mut GRFConfig {
    // SAFETY: The module's contract.
    unsafe { (*cur_gps()).grfconfig }
}

/// `StrMakeValid(name)` of a name read from a pseudo sprite.
#[allow(unsafe_code, reason = "the pseudo sprite's live bytes")]
pub(crate) fn str_make_valid(name: (*const u8, usize)) -> Vec<u8> {
    // SAFETY: The reader returns bytes of its pseudo sprite, which outlives the call.
    crate::string_validation::str_make_valid(unsafe { std::slice::from_raw_parts(name.0, name.1) })
}

/// `ClearTemporaryNewGRFData`: reset all `NewGRFData` that was used only while processing data.
#[allow(
    unsafe_code,
    reason = "the serialized loader's static (the module's contract)"
)]
fn clear_temporary_new_grf_data(gf: *mut GRFFile) {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut *LABELS.get() }.remove(&(gf as usize));
}

/// `DisableGrf`: disable a GRF. `message` is the error message or `STR_NULL`, `config` the
/// `GRFConfig` to disable, `None` for current. Returns the error message of the GRF for
/// further customisation, null for `STR_NULL`.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn disable_grf(message: StringID, config: Option<NonNull<GRFConfig>>) -> *mut GRFError {
    let gps = cur_gps();
    let file;
    let config = if let Some(config) = config {
        let config = config.as_ptr();
        // SAFETY: The module's contract: the config is live.
        file = crate::newgrf::get_file_by_grfid(unsafe { (*config).ident.grfid });
        config
    } else {
        // SAFETY: The module's contract.
        file = unsafe { (*gps).grffile };
        // SAFETY: As above.
        unsafe { (*gps).grfconfig }
    };

    // SAFETY: The module's contract.
    unsafe { (*config).status = GRFStatus::GCS_DISABLED };
    if !file.is_null() {
        clear_temporary_new_grf_data(file);
    }
    // SAFETY: The module's contract; each access ends with its statement.
    if config == unsafe { (*gps).grfconfig } {
        unsafe { (*gps).skip_sprites = -1 };
    }

    if message == STR_NULL {
        return ptr::null_mut();
    }

    // SAFETY: As above.
    let nfo_line = unsafe { (*gps).nfo_line };
    let it = crate::newgrf_config::find_or_emplace_error(
        config,
        STR_NEWGRF_ERROR_MSG_FATAL,
        nfo_line,
        message,
    );
    // SAFETY: As above.
    if config == unsafe { (*gps).grfconfig } {
        // SAFETY: The module's contract: `_cur_gps` is live, and the error just found or made
        // is live until the config's errors next change, which nothing does before this write.
        unsafe { (*it).param_value[0] = (*gps).nfo_line };
    }
    it
}

/// `DisableStaticNewGRFInfluencingNonStaticNewGRFs`: disable a static `NewGRF` when it is
/// influencing another (non-static) `NewGRF` as this could cause desyncs.
///
/// We could just tell the `NewGRF` querying that the file doesn't exist, but that might give
/// unwanted results. Disabling the `NewGRF` gives the best result as no `NewGRF` author can
/// complain about that.
fn disable_static_new_grf_influencing_non_static_new_grfs(c: NonNull<GRFConfig>) {
    let error = disable_grf(STR_NEWGRF_ERROR_STATIC_GRF_CAUSES_DESYNC, Some(c));
    set_data_to_name(error, cur_grfconfig());
}

/// `GRFUnsafe`: set the current `NewGRF` as unsafe for static use. Used during safety scan on
/// unsafe actions.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn grf_unsafe() {
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*cur_grfconfig()).flags.set(GRFConfigFlag::Unsafe) };

    // Skip remainder of GRF
    unsafe { (*cur_gps()).skip_sprites = -1 };
}

/// `InitNewGRFFile`: prepare loading a `NewGRF` file with its config, which names it and gives
/// its grfID and parameters.
#[expect(
    unsafe_code,
    reason = "the config's live name and parameters, and the loader's static (the module's contract)"
)]
fn init_new_grf_file(config: *const GRFConfig) {
    // SAFETY: The config's name is live, and the borrow ends with the lookup, which makes no
    // call.
    let newfile = crate::newgrf::get_file_by_filename(unsafe { filename_view(config).bytes() });
    if !newfile.is_null() {
        // We already loaded it once.
        // SAFETY: The module's contract.
        unsafe { (*cur_gps()).grffile = newfile };
        return;
    }

    native_assert!(crate::newgrf::grf_files_have_room()); // We must not invalidate pointers.
    let file = {
        // SAFETY: The module's contract: the config is live while the record copies its name,
        // grfID and parameters, and the borrow makes no call.
        let config = unsafe { &*config };
        GRFFile::from_config(config.filename.to_vec(), config.ident.grfid, &config.param)
    };
    // SAFETY: The module's contract.
    unsafe { (*cur_gps()).grffile = crate::newgrf::grf_files_emplace_back(file) };
}

/// `FinaliseObjectsArray`: add all new objects to the object array. Object properties can be
/// set at any time in the GRF file, so we can only add an object spec to the object array
/// after the file has finished loading.
///
/// File by file, every eligible spec is published in index order, then all of the file's specs
/// are deleted, published or not, and the vector's storage released.
#[expect(unsafe_code, reason = "the handles of the loaded files")]
fn finalise_objects_array(s: &Services) {
    for index in 0..crate::newgrf::grf_files_size() {
        // SAFETY: A loaded file is live while the loader runs, and none is added or removed
        // here.
        let file = unsafe { GRFFileRef::of(s.shared(), crate::newgrf::grf_file_at(index)) };
        for id in 0..file.objectspec_size() {
            let objectspec = file.objectspec_get(id);
            if !objectspec.is_null()
                && (s.shared().specs().object().has_grf_file)(objectspec)
                && crate::objects::is_enabled(s.objects(), objectspec)
            {
                (s.set_object_entity_spec)(objectspec);
            }
        }

        // Won't be used again
        file.objectspec_clear();
        file.objectspec_shrink_to_fit();
    }

    (s.bind_objects_to_classes)();
}

/// `ResetNewGRF`: reset and clear all `NewGRFs`.
#[allow(unsafe_code, reason = "the loader's statics (the module's contract)")]
fn reset_new_grf(s: &Services) {
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe {
        (*cur_gps()).grfconfig = ptr::null_mut();
        (*cur_gps()).grffile = ptr::null_mut();
    }
    crate::newgrf::grf_files_clear(s.shared());
    // The labels of the files `_grf_files.clear()` destroys.
    // SAFETY: As above.
    unsafe { &mut *LABELS.get() }.clear();

    // We store pointers to GRFFiles in many places, so need to ensure that the pointers do not
    // become invalid due to vector reallocation. Should not happen due to loading taking place
    // in multiple stages, but reserving when the size is known is good practice anyway.
    crate::newgrf::grf_files_reserve(crate::newgrf_config::list_len(
        crate::newgrf_config::grfconfig(),
    ));
}

/// `ResetNewGRFErrors`: clear all `NewGRF` errors.
#[expect(unsafe_code, reason = "the current configs (the module's contract)")]
fn reset_new_grf_errors() {
    let list = crate::newgrf_config::grfconfig();
    for i in 0..crate::newgrf_config::list_len(list) {
        // SAFETY: The module's contract; the borrow ends with the statement.
        unsafe { (*crate::newgrf_config::list_at(list, i)).errors.clear() };
    }
}

/// `ResetGRM`.
#[allow(unsafe_code, reason = "the loader's statics (the module's contract)")]
fn reset_grm() {
    // SAFETY: The module's contract; each borrow ends with its statement.
    unsafe { &mut *GRM_ENGINES.get() }.fill(0);
    unsafe { &mut *GRM_CARGOES.get() }.fill(0);
}

/// `ResetNewGRFData`: reset all `NewGRF` loaded data.
#[allow(
    unsafe_code,
    reason = "the loader's and engine loader's statics and the tables' unported resets (the module's contract)"
)]
pub(crate) fn reset_new_grf_data(s: &Services) {
    let engine = s.engine();
    // SAFETY (each call of this body into an unported reset): the module's contract.
    unsafe {
        crate::newgrf_text::clean_up_strings();
        crate::newgrf_townname::clean_up_grf_town_names();
    }

    crate::newgrf_badge::reset_badges();

    // Copy/reset original engine info data
    crate::engine_loading::setup_engines(engine);

    // Copy/reset original bridge info data
    (s.reset_bridges)();

    // Reset rail type information
    crate::type_registry::reset_rail_types(s.types());

    // Copy/reset original road type info data
    crate::type_registry::reset_road_types(s.types());

    // Allocate temporary refit/cargo class data
    crate::engine_loading::resize_gted((engine.get_pool_size)());

    // Fill rail type label temporary data for default trains
    for e in iterate_type(engine.capabilities, VehicleType::VEH_TRAIN) {
        crate::engine_loading::fill_rail_type_labels(engine, e);
    }

    // Reset GRM reservations
    reset_grm();

    // Reset generic feature callback lists
    unsafe { crate::newgrf_generic::reset_generic_callbacks(s.generic) };

    // Reset price base data
    crate::company::reset_price_base_multipliers();

    // Reset the curencies array
    (s.reset_currencies)();

    // Reset the house array
    crate::house_definition::reset(unsafe { &*s.houses });

    // Reset the industries structures
    unsafe {
        crate::industry::definitions::reset(s.shared().settings().landscape(), &*s.industry);
    }

    // Reset the objects.
    unsafe { crate::newgrf_object::ObjectClass::reset(s.object_classes) };
    (s.reset_objects)();

    // Reset station classes
    unsafe { crate::newgrf_station::StationClass::reset(s.station_classes) };

    // Reset airport-related structures
    unsafe {
        crate::newgrf_airport::AirportClass::reset(s.airport_classes);
        crate::airport_definitions::reset_airports(s.airports);
        crate::airport_definitions::reset_airport_tiles(s.airports);
    }

    // Reset road stop classes
    unsafe { crate::newgrf_roadstop::RoadStopClass::reset(s.roadstop_classes) };

    // Reset canal sprite groups and flags
    crate::newgrf_canal::reset_water_features();

    (s.reset_faces)();

    // Reset the snowline table.
    crate::snow_line::clear_snow_line(s.global().shared());

    // Reset NewGRF files
    reset_new_grf(s);

    // Reset NewGRF errors.
    reset_new_grf_errors();

    // Set up the default cargo types
    crate::cargo_registry::setup_cargo_for_climate(s.cargo(), s.shared().settings().landscape());

    // Reset misc GRF features and train list display variables
    crate::newgrf::set_misc_grf_features(GrfMiscBits::from_base(0));

    crate::newgrf::set_has_2cc(false);
    crate::newgrf::set_used_liveries(1 << LiveryScheme::LS_DEFAULT.to_underlying());
    crate::newgrf::set_shore(ShoreReplacement::SHORE_REPLACE_NONE);
    crate::newgrf::set_tram(TramReplacement::TRAMWAY_REPLACE_DEPOT_NONE);

    // Clear all GRF overrides
    unsafe { &mut *crate::engine_loading::GRF_ID_OVERRIDES.get() }.clear();

    (s.initialize_sounds)();
    (s.clean_spritegroups)();
    crate::newgrf_act2::reset_callbacks(false);
}

/// [`reset_new_grf_data`] for C++'s `ResetNewGRFData` facade.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_reset(s: &Services) {
    reset_new_grf_data(s);
}

/// `InitializePatchFlags`: initialize the `TTDPatch` flags.
#[allow(
    unsafe_code,
    reason = "the loader's static and the catalog's settings (the module's contract)"
)]
#[allow(
    clippy::identity_op,
    reason = "the zero flags InitializePatchFlags (newgrf/newgrf_act7_9.cpp) writes as terms with their comments"
)]
fn initialize_patch_flags(s: &Services) {
    let shared = s.shared();
    let settings = shared.settings();
    // SAFETY: The module's contract: the catalog addresses process-wide settings. Each word is
    // computed before its store borrows the flags, so no borrow spans a call into C++.
    unsafe {
        let flags = TTDPATCH_FLAGS.get();
        let flag = (u32::from(settings.never_expire_airports.read()) << 0x0C)  // keepsmallairport
            | (1 << 0x0D)                                                     // newairports
            | (1 << 0x0E)                                                     // largestations
            | (u32::from(settings.max_bridge_length.read() > 16) << 0x0F)     // longbridges
            | (0 << 0x10)                                                     // loadtime
            | (1 << 0x12)                                                     // presignals
            | (1 << 0x13)                                                     // extpresignals
            | (u32::from(settings.never_expire_vehicles.read()) << 0x16)      // enginespersist
            | (1 << 0x1B)                                                     // multihead
            | (1 << 0x1D)                                                     // lowmemory
            | (1 << 0x1E); // generalfixes
        (*flags)[0] = flag;

        let flag = (u32::from(settings.station_noise_level()) << 0x07) // moreairports - based on units of noise
            | (1 << 0x08)                                             // mammothtrains
            | (1 << 0x09)                                             // trainrefit
            | (0 << 0x0B)                                             // subsidiaries
            | (u32::from(settings.gradual_loading.read()) << 0x0C)    // gradualloading
            | (1 << 0x12)                                             // unifiedmaglevmode - set bit 0 mode. Not relevant to OTTD
            | (1 << 0x13)                                             // unifiedmaglevmode - set bit 1 mode
            | (1 << 0x14)                                             // bridgespeedlimits
            | (1 << 0x16)                                             // eternalgame
            | (1 << 0x17)                                             // newtrains
            | (1 << 0x18)                                             // newrvs
            | (1 << 0x19)                                             // newships
            | (1 << 0x1A)                                             // newplanes
            | (u32::from(settings.train_signal_side.read() == 1) << 0x1B) // signalsontrafficside
            | (u32::from(!settings.disable_elrails.read()) << 0x1C); // electrifiedrailway
        (*flags)[1] = flag;

        let flag = (1 << 0x01)                                        // loadallgraphics - obsolete
            | (1 << 0x03)                                             // semaphores
            | (1 << 0x0A)                                             // newobjects
            | (0 << 0x0B)                                             // enhancedgui
            | (0 << 0x0C)                                             // newagerating
            | (u32::from((shared.build_on_slopes)()) << 0x0D)         // buildonslopes
            | (1 << 0x0E)                                             // fullloadany
            | (1 << 0x0F)                                             // planespeed
            | (0 << 0x10)                                             // moreindustriesperclimate - obsolete
            | (0 << 0x11)                                             // moretoylandfeatures
            | (1 << 0x12)                                             // newstations
            | (1 << 0x13)                                             // tracktypecostdiff
            | (1 << 0x14)                                             // manualconvert
            | (u32::from((shared.build_on_slopes)()) << 0x15)         // buildoncoasts
            | (1 << 0x16)                                             // canals
            | (1 << 0x17)                                             // newstartyear
            | (u32::from(settings.freight_trains.read() > 1) << 0x18) // freighttrains
            | (1 << 0x19)                                             // newhouses
            | (1 << 0x1A)                                             // newbridges
            | (1 << 0x1B)                                             // newtownnames
            | (1 << 0x1C)                                             // moreanimation
            | (u32::from(settings.wagon_speed_limits.read()) << 0x1D) // wagonspeedlimits
            | (1 << 0x1E)                                             // newshistory
            | (0 << 0x1F); // custombridgeheads
        (*flags)[2] = flag;

        let flag = (0 << 0x00)                                        // newcargodistribution
            | (1 << 0x01)                                             // windowsnap
            | (u32::from(!(settings.allow_town_roads.read() || crate::genworld::generating())) << 0x02) // townbuildnoroad
            | (1 << 0x03)                                             // pathbasedsignalling
            | (0 << 0x04)                                             // aichoosechance
            | (1 << 0x05)                                             // resolutionwidth
            | (1 << 0x06)                                             // resolutionheight
            | (1 << 0x07)                                             // newindustries
            | (u32::from(settings.improved_load.read()) << 0x08)      // fifoloading
            | (0 << 0x09)                                             // townroadbranchprob
            | (0 << 0x0A)                                             // tempsnowline
            | (1 << 0x0B)                                             // newcargo
            | (1 << 0x0C)                                             // enhancemultiplayer
            | (1 << 0x0D)                                             // onewayroads
            | (1 << 0x0E)                                             // irregularstations
            | (1 << 0x0F)                                             // statistics
            | (1 << 0x10)                                             // newsounds
            | (1 << 0x11)                                             // autoreplace
            | (1 << 0x12)                                             // autoslope
            | (0 << 0x13)                                             // followvehicle
            | (1 << 0x14)                                             // trams
            | (0 << 0x15)                                             // enhancetunnels
            | (1 << 0x16)                                             // shortrvs
            | (1 << 0x17)                                             // articulatedrvs
            | (u32::from(settings.dynamic_engines()) << 0x18)         // dynamic engines
            | (1 << 0x1E)                                             // variablerunningcosts
            | (1 << 0x1F); // any switch is on
        (*flags)[3] = flag;

        let flag = (1 << 0x00)                                        // larger persistent storage
            | (u32::from(settings.inflation.read()) << 0x01)          // inflation is on
            | (1 << 0x02); // extended string range
        (*flags)[4] = flag;
    }
}

/// `GetParamVal`: the value of `param`. `cond_val`, the condition value of actions 7 and 9,
/// is modified for `0x85`; action D passes `None`.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the loader's static (the module's contract)"
)]
pub(crate) fn get_param_val(s: &Services, param: u8, cond_val: Option<&mut u32>) -> u32 {
    let gps = cur_gps();
    // First handle variable common with VarAction2
    let global = s.global();
    // SAFETY: The module's contract; the current file is null or live.
    let grffile = unsafe { GRFFileRef::new(global.shared(), (*gps).grffile) };
    if let Some(value) =
        crate::newgrf::get_global_variable(global, param.wrapping_sub(0x80), grffile)
    {
        return value;
    }

    // Non-common variable
    match param {
        // GRF loading stage
        0x84 => {
            let mut res = 0;

            // SAFETY: The module's contract; each access ends with its statement.
            let stage = unsafe { (*gps).stage };
            if stage > GrfLoadingStage::GLS_INIT {
                set_bit(&mut res, 0);
            }
            if stage == GrfLoadingStage::GLS_RESERVE {
                set_bit(&mut res, 8);
            }
            if stage == GrfLoadingStage::GLS_ACTIVATION {
                set_bit(&mut res, 9);
            }
            res
        }

        // TTDPatch flags, only for bit tests
        0x85 => {
            if let Some(cond_val) = cond_val {
                let index = *cond_val / 0x20;
                // SAFETY: The module's contract; the borrow ends with the statement.
                let flags = unsafe { &*TTDPATCH_FLAGS.get() };
                let param_val = if (index as usize) < flags.len() {
                    flags[index as usize]
                } else {
                    0
                };
                *cond_val %= 0x20;
                param_val
            } else {
                // Supported in Action 0x07 and 0x09, not 0x0D
                0
            }
        }

        // GRF ID check
        0x88 => 0,

        // case 0x99: Global ID offset not implemented
        _ => {
            // GRF Parameter
            if param < 0x80 {
                // SAFETY: The module's contract: actions run with a live current file.
                return unsafe { GRFFileRef::of(s.shared(), (*gps).grffile) }
                    .get_param(u32::from(param));
            }

            // In-game variable.
            grf_msg!(1, "Unsupported in-game variable 0x{:02X}", param);
            u32::MAX
        }
    }
}

/// The current file of an action, which the original dereferences untested.
#[allow(unsafe_code, reason = "a field of `_cur_gps` (the module's contract)")]
pub(crate) fn cur_grffile(s: &Services) -> GRFFileRef<'_> {
    // SAFETY: The module's contract: the loader runs an action only with a live current file.
    unsafe { GRFFileRef::of(s.shared(), (*cur_gps()).grffile) }
}

/// `CfgApply`: Action 0x06.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the loader's static (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint8_t parameter of GetParamVal and the uint8_t stores and GB of CfgApply (newgrf/newgrf_act6.cpp)"
)]
fn cfg_apply(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <06> <param-num> <param-size> <offset> ... <FF>
    //
    // B param-num     Number of parameter to substitute (First = "zero")
    //                 Ignored if that parameter was not specified in newgrf.cfg
    // B param-size    How many bytes to replace.  If larger than 4, the
    //                 bytes of the following parameter are used.  In that
    //                 case, nothing is applied unless *all* parameters
    //                 were specified.
    // B offset        Offset into data from beginning of next sprite
    //                 to place where parameter is to be stored.

    let gps = cur_gps();
    // Preload the next sprite
    // SAFETY: The module's contract.
    let file = unsafe { (*gps).file };
    let pos = (s.get_pos)(file);
    let num = if (s.get_container_version)(file) >= 2 {
        (s.read_dword)(file)
    } else {
        u32::from((s.read_word)(file))
    };
    let r#type = (s.read_byte)(file);

    // Check if the sprite is a pseudo sprite. We can't operate on real sprites.
    if r#type != 0xFF {
        grf_msg!(2, "CfgApply: Ignoring (next sprite is real, unsupported)");

        // Reset the file position to the start of the next sprite
        (s.seek_to)(file, pos, SEEK_SET);
        return Ok(());
    }

    // Get (or create) the override for the next sprite.
    // SAFETY: The module's contract.
    let location = GRFLocation {
        grfid: unsafe { (*(*gps).grfconfig).ident.grfid },
        nfoline: unsafe { (*gps).nfo_line }.wrapping_add(1),
    };
    // SAFETY: The module's contract: no other borrow of the overrides is live, and the
    // borrow ends before the body calls C++ other than the file's reads.
    let preload_sprite = unsafe { &mut *GRF_LINE_TO_ACTION6_SPRITE_OVERRIDE.get() }
        .entry(location)
        .or_default();

    // Load new sprite data if it hasn't already been loaded.
    if preload_sprite.is_empty() {
        preload_sprite.resize(num as usize, 0);
        (s.read_block)(file, preload_sprite.as_mut_ptr(), num as usize);
    }

    // Reset the file position to the start of the next sprite
    (s.seek_to)(file, pos, SEEK_SET);

    // Now perform the Action 0x06 on our data.
    loop {
        // Read the parameter to apply. 0xFF indicates no more data to change.
        let param_num = u32::from(buf.read_byte()?);
        if param_num == 0xFF {
            break;
        }

        // Get the size of the parameter to use. If the size covers multiple double words,
        // sequential parameter values are used.
        let mut param_size = u32::from(buf.read_byte()?);

        // Bit 7 of param_size indicates we should add to the original value instead of
        // replacing it.
        let add_value = has_bit(param_size, 7);
        param_size = gb(param_size, 0, 7);

        // Where to apply the data to within the pseudo sprite data.
        let offset = u32::from(buf.read_extended_byte()?);

        // If the parameter is a GRF parameter (not an internal variable) check if it (and all
        // further sequential parameters) has been defined.
        if param_num < 0x80
            && param_num.wrapping_add(param_size.wrapping_sub(1) / 4) as usize
                >= cur_grffile(s).param_size()
        {
            grf_msg!(
                2,
                "CfgApply: Ignoring (param {} not set)",
                param_num.wrapping_add(param_size.wrapping_sub(1) / 4)
            );
            break;
        }

        grf_msg!(
            8,
            "CfgApply: Applying {} bytes from parameter 0x{:02X} at offset 0x{:04X}",
            param_size,
            param_num,
            offset
        );

        let mut carry = false;
        let mut i = 0;
        while i < param_size && offset.wrapping_add(i) < num {
            let value = get_param_val(s, param_num.wrapping_add(i / 4) as u8, None);
            // Reset carry flag for each iteration of the variable (only really matters if
            // param_size is greater than 4)
            if i % 4 == 0 {
                carry = false;
            }

            // SAFETY: The module's contract: `get_param_val` does not touch the overrides,
            // and the borrow ends with the statement.
            let preload_sprite = unsafe { &mut *GRF_LINE_TO_ACTION6_SPRITE_OVERRIDE.get() }
                .get_mut(&location)
                .expect("override entry was created before loop");
            let target = &mut preload_sprite[offset.wrapping_add(i) as usize];
            if add_value {
                let new_value =
                    u32::from(*target) + gb(value, ((i % 4) * 8) as u8, 8) + u32::from(carry);
                *target = gb(new_value, 0, 8) as u8;
                // Check if the addition overflowed
                carry = new_value >= 256;
            } else {
                *target = gb(value, ((i % 4) * 8) as u8, 8) as u8;
            }
            i += 1;
        }
    }
    Ok(())
}

/// `SkipIf`: Action 0x07 and Action 0x09.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the loader's static (the module's contract)"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, SkipIf (newgrf/newgrf_act7_9.cpp)"
)]
fn skip_if(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <07/09> <param-num> <param-size> <condition-type> <value> <num-sprites>
    //
    // B param-num
    // B param-size
    // B condition-type
    // V value
    // B num-sprites
    let gps = cur_gps();
    let mut cond_val = 0;
    let mut mask = 0;

    let param = buf.read_byte()?;
    let mut paramsize = buf.read_byte()?;
    let condtype = buf.read_byte()?;

    if condtype < 2 {
        // Always 1 for bit tests, the given value should be ignored.
        paramsize = 1;
    }

    match paramsize {
        8 => {
            cond_val = buf.read_dword()?;
            mask = buf.read_dword()?;
        }
        4 => {
            cond_val = buf.read_dword()?;
            mask = 0xFFFF_FFFF;
        }
        2 => {
            cond_val = u32::from(buf.read_word()?);
            mask = 0x0000_FFFF;
        }
        1 => {
            cond_val = u32::from(buf.read_byte()?);
            mask = 0x0000_00FF;
        }
        _ => {}
    }

    if param < 0x80 && cur_grffile(s).param_size() <= usize::from(param) {
        grf_msg!(7, "SkipIf: Param {} undefined, skipping test", param);
        return Ok(());
    }

    grf_msg!(
        7,
        "SkipIf: Test condtype {}, param 0x{:02X}, condval 0x{:08X}",
        condtype,
        param,
        cond_val
    );

    // condtypes that do not use 'param' are always valid.
    // condtypes that use 'param' are either not valid for param 0x88, or they are only valid
    // for param 0x88.
    let result = if condtype >= 0x0B {
        // Tests that ignore 'param'
        match condtype {
            0x0B => !is_valid_cargo_type(crate::cargo_registry::get_cargo_type_by_label(
                CargoLabel::from_base(cond_val.swap_bytes()),
            )),
            0x0C => is_valid_cargo_type(crate::cargo_registry::get_cargo_type_by_label(
                CargoLabel::from_base(cond_val.swap_bytes()),
            )),
            0x0D => {
                crate::type_registry::get_rail_type_by_label(
                    RailTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                ) == RailType::INVALID_RAILTYPE
            }
            0x0E => {
                crate::type_registry::get_rail_type_by_label(
                    RailTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                ) != RailType::INVALID_RAILTYPE
            }
            0x0F => {
                let rt = crate::type_registry::get_road_type_by_label(
                    RoadTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                );
                rt == RoadType::INVALID_ROADTYPE
                    || !crate::road::availability::road_type_is_road(rt)
            }
            0x10 => {
                let rt = crate::type_registry::get_road_type_by_label(
                    RoadTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                );
                rt != RoadType::INVALID_ROADTYPE && crate::road::availability::road_type_is_road(rt)
            }
            0x11 => {
                let rt = crate::type_registry::get_road_type_by_label(
                    RoadTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                );
                rt == RoadType::INVALID_ROADTYPE
                    || !crate::road::availability::road_type_is_tram(rt)
            }
            0x12 => {
                let rt = crate::type_registry::get_road_type_by_label(
                    RoadTypeLabel::from_base(cond_val.swap_bytes()),
                    true,
                );
                rt != RoadType::INVALID_ROADTYPE && crate::road::availability::road_type_is_tram(rt)
            }
            _ => {
                grf_msg!(
                    1,
                    "SkipIf: Unsupported condition type {:02X}. Ignoring",
                    condtype
                );
                return Ok(());
            }
        }
    } else if param == 0x88 {
        // GRF ID checks

        let mut c = NonNull::new(crate::newgrf_config::get_grf_config(cond_val, mask));

        // SAFETY: The module's contract: each config is live; each read ends with its
        // statement.
        if let Some(config) = c
            // SAFETY: The module's contract; the access ends with its statement.
            && unsafe { (*config.as_ptr()).flags.test(GRFConfigFlag::Static) }
            // SAFETY: The module's contract; the access ends with its statement.
            && !unsafe { (*(*gps).grfconfig).flags.test(GRFConfigFlag::Static) }
            && (s.finance.networking)()
        {
            disable_static_new_grf_influencing_non_static_new_grfs(config);
            c = None;
        }

        if condtype != 10 && c.is_none() {
            grf_msg!(
                7,
                "SkipIf: GRFID 0x{:08X} unknown, skipping test",
                cond_val.swap_bytes()
            );
            return Ok(());
        }

        // Every test but 0x0A has a config here.
        // SAFETY: The module's contract: the config is live.
        let status = || unsafe {
            (*c.expect("config presence checked before calling status")
                .as_ptr())
            .status
        };
        match condtype {
            // Tests 0x06 to 0x0A are only for param 0x88, GRFID checks
            // Is GRFID active?
            0x06 => status() == GRFStatus::GCS_ACTIVATED,

            // Is GRFID non-active?
            0x07 => status() != GRFStatus::GCS_ACTIVATED,

            // GRFID is not but will be active?
            0x08 => status() == GRFStatus::GCS_INITIALISED,

            // GRFID is or will be active?
            0x09 => status() == GRFStatus::GCS_ACTIVATED || status() == GRFStatus::GCS_INITIALISED,

            // GRFID is not nor will be active
            0x0A => {
                // This is the only condtype that doesn't get ignored if the GRFID is not found
                c.is_none()
                    || status() == GRFStatus::GCS_DISABLED
                    || status() == GRFStatus::GCS_NOT_FOUND
            }

            _ => {
                grf_msg!(
                    1,
                    "SkipIf: Unsupported GRF condition type {:02X}. Ignoring",
                    condtype
                );
                return Ok(());
            }
        }
    } else {
        // Tests that use 'param' and are not GRF ID checks.
        // cond_val is modified for param == 0x85
        let param_val = get_param_val(s, param, Some(&mut cond_val));
        match condtype {
            0x00 => param_val & 1u32.wrapping_shl(cond_val) != 0,
            0x01 => param_val & 1u32.wrapping_shl(cond_val) == 0,
            0x02 => (param_val & mask) == cond_val,
            0x03 => (param_val & mask) != cond_val,
            0x04 => (param_val & mask) < cond_val,
            0x05 => (param_val & mask) > cond_val,
            _ => {
                grf_msg!(
                    1,
                    "SkipIf: Unsupported condition type {:02X}. Ignoring",
                    condtype
                );
                return Ok(());
            }
        }
    };

    if !result {
        grf_msg!(2, "SkipIf: Not skipping sprites, test was false");
        return Ok(());
    }

    let numsprites = buf.read_byte()?;

    // numsprites can be a GOTO label if it has been defined in the GRF file. The jump will
    // always be the first matching label that follows the current nfo_line. If no matching
    // label is found, the first matching label in the file is used.
    let mut choice: Option<GRFLabel> = None;
    // SAFETY: The module's contract; the borrow ends with the loop, which calls nothing.
    let nfo_line = unsafe { (*gps).nfo_line };
    // SAFETY: The module's contract; the access ends with its statement.
    if let Some(labels) = unsafe { &*LABELS.get() }.get(&(cur_grffile(s).as_ptr() as usize)) {
        for label in labels {
            if label.label != numsprites {
                continue;
            }

            // Remember a goto before the current line
            if choice.is_none() {
                choice = Some(*label);
            }
            // If we find a label here, this is definitely good
            if label.nfo_line > nfo_line {
                choice = Some(*label);
                break;
            }
        }
    }

    if let Some(choice) = choice {
        grf_msg!(
            2,
            "SkipIf: Jumping to label 0x{:X} at line {}, test was true",
            choice.label,
            choice.nfo_line
        );
        // SAFETY: The module's contract; each access ends with its statement.
        (s.seek_to)(unsafe { (*gps).file }, choice.pos, SEEK_SET);
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*gps).nfo_line = choice.nfo_line };
        return Ok(());
    }

    grf_msg!(2, "SkipIf: Skipping {} sprites, test was true", numsprites);
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*gps).skip_sprites = i32::from(numsprites) };
    // SAFETY: The module's contract; the access ends with its statement.
    if unsafe { (*gps).skip_sprites } == 0 {
        // Zero means there are no sprites to skip, so we use -1 to indicate that all further
        // sprites should be skipped.
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*gps).skip_sprites = -1 };

        // If an action 8 hasn't been encountered yet, disable the grf.
        // SAFETY: The module's contract; the access ends with its statement.
        let expected = if unsafe { (*gps).stage } < GrfLoadingStage::GLS_RESERVE {
            GRFStatus::GCS_INITIALISED
        } else {
            GRFStatus::GCS_ACTIVATED
        };
        // SAFETY: The module's contract; the access ends with its statement.
        if unsafe { (*(*gps).grfconfig).status } != expected {
            disable_grf(STR_NULL, None);
        }
    }
    Ok(())
}

/// `ScanInfo`: Action 0x08 (`GLS_FILESCAN`).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
fn scan_info(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    let gps = cur_gps();
    let grf_version = buf.read_byte()?;
    let grfid = buf.read_dword()?;
    let name = buf.read_string();

    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*(*gps).grfconfig).ident.grfid = grfid };

    if !(2..=8).contains(&grf_version) {
        unsafe { (*(*gps).grfconfig).flags.set(GRFConfigFlag::Invalid) };
        debug!(
            grf,
            0,
            "{}: NewGRF \"{}\" (GRFID {:08X}) uses GRF version {}, which is incompatible with this version of OpenTTD.",
            Bytes(unsafe { filename_view((*gps).grfconfig).bytes() }),
            Bytes(&str_make_valid(name)),
            grfid.swap_bytes(),
            grf_version
        );
    }

    // GRF IDs starting with 0xFF are reserved for internal TTDPatch use
    if gb(grfid, 0, 8) == 0xFF {
        unsafe { (*(*gps).grfconfig).flags.set(GRFConfigFlag::System) };
    }

    // SAFETY: The pseudo sprite's bytes outlive the call, and the config is live.
    crate::newgrf_text::add_grf_text_to_wrapper(
        s.text(),
        unsafe { &raw mut (*(*gps).grfconfig).name },
        0x7F,
        grfid,
        false,
        unsafe { std::slice::from_raw_parts(name.0, name.1) },
    );

    if buf.has_data(1) {
        let info = buf.read_string_bytes();
        // SAFETY: As above.
        crate::newgrf_text::add_grf_text_to_wrapper(
            s.text(),
            unsafe { &raw mut (*(*gps).grfconfig).info },
            0x7F,
            grfid,
            true,
            info,
        );
    }

    // GLS_INFOSCAN only looks for the action 8, so we can skip the rest of the file
    unsafe { (*gps).skip_sprites = -1 };
    Ok(())
}

/// `GRFInfo`: Action 0x08.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
fn grf_info(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <08> <version> <grf-id> <name> <info>
    //
    // B version       newgrf version, currently 06
    // 4*B grf-id      globally unique ID of this .grf file
    // S name          name of this .grf set
    // S info          string describing the set, and e.g. author and copyright

    let gps = cur_gps();
    let version = buf.read_byte()?;
    let grfid = buf.read_dword()?;
    let name = buf.read_string();

    // SAFETY: The module's contract; each access ends with its statement.
    if unsafe { (*gps).stage } < GrfLoadingStage::GLS_RESERVE
        // SAFETY: The module's contract; the access ends with its statement.
        && unsafe { (*(*gps).grfconfig).status } != GRFStatus::GCS_UNKNOWN
    {
        disable_grf(STR_NEWGRF_ERROR_MULTIPLE_ACTION_8, None);
        return Ok(());
    }

    let grffile = cur_grffile(s);
    if grffile.grfid() != grfid {
        debug!(
            grf,
            0,
            "GRFInfo: GRFID {:08X} in FILESCAN stage does not match GRFID {:08X} in INIT/RESERVE/ACTIVATION stage",
            grffile.grfid().swap_bytes(),
            grfid.swap_bytes()
        );
        grffile.set_grfid(grfid);
    }

    grffile.set_grf_version(version);
    // SAFETY: The module's contract; the access ends with its statement.
    unsafe {
        (*(*gps).grfconfig).status = if (*gps).stage < GrfLoadingStage::GLS_RESERVE {
            GRFStatus::GCS_INITIALISED
        } else {
            GRFStatus::GCS_ACTIVATED
        }
    };

    // Do swap the GRFID for displaying purposes since people expect that
    // SAFETY: The module's contract; the access ends with its statement.
    let config = unsafe { (*gps).grfconfig };
    debug!(
        grf,
        1,
        "GRFInfo: Loaded GRFv{} set {:08X} - {} (palette: {}, version: {})",
        version,
        grfid.swap_bytes(),
        Bytes(&str_make_valid(name)),
        // SAFETY: The module's contract; the access ends with its statement.
        if unsafe { (*config).palette } & GRFPalette::GRFP_USE_MASK.to_underlying() != 0 {
            "Windows"
        } else {
            "DOS"
        },
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*config).version }
    );
    Ok(())
}

/// `SafeParamSet`: Action 0x0D (`GLS_SAFETYSCAN`).
fn safe_param_set(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    let target = buf.read_byte()?;

    // Writing GRF parameters and some bits of 'misc GRF features' are safe.
    if target < 0x80 || target == 0x9E {
        return Ok(());
    }

    // GRM could be unsafe, but as here it can only happen after other GRFs
    // are loaded, it should be okay. If the GRF tried to use the slots it
    // reserved, it would be marked unsafe anyway. GRM for (e.g. bridge)
    // sprites  is considered safe.
    grf_unsafe();
    Ok(())
}

/// `GetPatchVariable`.
#[allow(unsafe_code, reason = "the catalog's settings (the module's contract)")]
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "the uint32_t return and the uint8_t map edges of GetPatchVariable (newgrf/newgrf_actd.cpp)"
)]
fn get_patch_variable(s: &Services, param: u8) -> u32 {
    let shared = s.shared();
    let settings = shared.settings();
    match param {
        // start year - 1920
        0x0B => (settings
            .starting_year()
            .max(CalendarTime::ORIGINAL_BASE_YEAR)
            - CalendarTime::ORIGINAL_BASE_YEAR)
            .base() as u32,

        // freight trains weight factor
        // SAFETY: The module's contract: the catalog addresses the process-wide setting.
        0x0E => u32::from(unsafe { settings.freight_trains.read() }),

        // empty wagon speed increase
        0x0F => 0,

        // plane speed factor; our patch option is reversed from TTDPatch's, the following is
        // good for 1x, 2x and 4x (most common?) and... well not really for 3x.
        0x10 => match (shared.plane_speed)() {
            3 | 2 => 2,
            1 => 4,
            _ => 1,
        },

        // 2CC colourmap base sprite
        0x11 => SPR_2CCMAP_BASE,

        // map size: format = -MABXYSS
        // M  : the type of map
        //       bit 0 : set   : squared map. Bit 1 is now not relevant
        //               clear : rectangle map. Bit 1 will indicate the bigger edge of the map
        //       bit 1 : set   : Y is the bigger edge. Bit 0 is clear
        //               clear : X is the bigger edge.
        // A  : minimum edge(log2) of the map
        // B  : maximum edge(log2) of the map
        // XY : edges(log2) of each side of the map.
        // SS : combination of both X and Y, thus giving the size(log2) of the map
        0x13 => {
            let mut map_bits = 0;
            // subtraction is required to make the minimal size (64) zero based
            let log_x = shared.map().log_x.wrapping_sub(6) as u8;
            let log_y = shared.map_log_y().wrapping_sub(6) as u8;
            let max_edge = log_x.max(log_y);

            if log_x == log_y {
                // we have a squared map, since both edges are identical
                set_bit(&mut map_bits, 0);
            } else if max_edge == log_y {
                // edge Y been the biggest, mark it
                set_bit(&mut map_bits, 1);
            }

            (map_bits << 24)
                | (u32::from(log_x.min(log_y)) << 20)
                | (u32::from(max_edge) << 16)
                | (u32::from(log_x) << 12)
                | (u32::from(log_y) << 8)
                | (u32::from(log_x) + u32::from(log_y))
        }

        // The maximum height of the map.
        0x14 => u32::from(settings.map_height_limit()),

        // Extra foundations base sprite
        0x15 => SPR_SLOPES_BASE,

        // Shore base sprite
        0x16 => SPR_SHORE_BASE,

        // Game map seed
        // SAFETY: As above.
        0x17 => unsafe { settings.generation_seed.read() },

        _ => {
            grf_msg!(2, "ParamSet: Unknown Patch variable 0x{:02X}.", param);
            0
        }
    }
}

/// `PerformGRM` over `grm`'s `size` entries from `grm`. The original's `std::span` is kept as
/// its base and size: operation 6 indexes it with a GRF parameter and no range test, and for
/// vehicles it is a window of `_grm_engines`.
#[allow(
    unsafe_code,
    reason = "the raw window of a GRM static the original indexes unchecked"
)]
fn perform_grm(
    s: &Services,
    grm: *mut u32,
    size_of_grm: usize,
    count: u16,
    op: u8,
    target: u8,
    r#type: &str,
) -> u32 {
    let mut start: u32 = 0;
    let mut size: u32 = 0;

    if op == 6 {
        // Return GRFID of set that reserved ID
        // SAFETY: The original reads `grm[param]` unchecked; the window lies in a static.
        return unsafe {
            grm.add(cur_grffile(s).get_param(u32::from(target)) as usize)
                .read()
        };
    }

    // With an operation of 2 or 3, we want to reserve a specific block of IDs
    if op == 2 || op == 3 {
        start = cur_grffile(s).get_param(u32::from(target));
    }

    let mut i = start;
    while (i as usize) < size_of_grm {
        // SAFETY: `i` is below the window's size.
        if unsafe { grm.add(i as usize).read() } == 0 {
            size += 1;
        } else {
            if op == 2 || op == 3 {
                break;
            }
            start = i.wrapping_add(1);
            size = 0;
        }

        if size == u32::from(count) {
            break;
        }
        i += 1;
    }

    if size == u32::from(count) {
        // Got the slot...
        if op == 0 || op == 3 {
            grf_msg!(
                2,
                "ParamSet: GRM: Reserving {} {} at {}",
                count,
                r#type,
                start
            );
            let grfid = cur_grffile(s).grfid();
            for i in 0..u32::from(count) {
                // SAFETY: The block of `count` free entries from `start` lies in the window.
                unsafe { grm.add(start.wrapping_add(i) as usize).write(grfid) };
            }
        }
        return start;
    }

    // Unable to allocate
    if op != 4 && op != 5 {
        // Deactivate GRF
        grf_msg!(
            0,
            "ParamSet: GRM: Unable to allocate {} {}, deactivating",
            count,
            r#type
        );
        disable_grf(STR_NEWGRF_ERROR_GRM_FAILED, None);
        return u32::MAX;
    }

    grf_msg!(1, "ParamSet: GRM: Unable to allocate {} {}", count, r#type);
    u32::MAX
}

/// `ParamSet`'s operation `oper` on its two sources, or `None` for an unknown operation.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "ParamSet's (int32_t) casts of the uint32_t sources and the uint32_t result"
)]
#[allow(
    clippy::manual_checked_ops,
    reason = "ParamSet's divisions and modulos (newgrf/newgrf_actd.cpp) test src2 before they divide"
)]
fn param_set_operation<'s>(
    sprite_groups: impl Fn() -> &'s crate::newgrf_spritegroup::Services,
    oper: u8,
    src1: u32,
    src2: u32,
) -> Option<u32> {
    Some(match oper {
        0x00 => src1,

        0x01 => src1.wrapping_add(src2),

        0x02 => src1.wrapping_sub(src2),

        0x03 => src1.wrapping_mul(src2),

        0x04 => (src1 as i32).wrapping_mul(src2 as i32) as u32,

        0x05 => {
            if (src2 as i32) < 0 {
                src1.wrapping_shr((src2 as i32).wrapping_neg() as u32)
            } else {
                // Same behaviour as in EvalAdjustT, mask 'value' to 5 bits, which should
                // behave the same on all architectures.
                src1.wrapping_shl(src2 & 0x1F)
            }
        }

        0x06 => {
            if (src2 as i32) < 0 {
                (src1 as i32).wrapping_shr((src2 as i32).wrapping_neg() as u32) as u32
            } else {
                // Same behaviour as in EvalAdjustT, mask 'value' to 5 bits, which should
                // behave the same on all architectures.
                (src1 as i32).wrapping_shl(src2 & 0x1F) as u32
            }
        }

        // Bitwise AND
        0x07 => src1 & src2,

        // Bitwise OR
        0x08 => src1 | src2,

        // Unsigned division
        0x09 => {
            if src2 == 0 {
                src1
            } else {
                src1 / src2
            }
        }

        // Signed division
        0x0A => {
            if src2 == 0 {
                src1
            } else {
                crate::newgrf_spritegroup::int_divide(sprite_groups, src1 as i32, src2 as i32)
                    as u32
            }
        }

        // Unsigned modulo
        0x0B => {
            if src2 == 0 {
                src1
            } else {
                src1 % src2
            }
        }

        // Signed modulo
        0x0C => {
            if src2 == 0 {
                src1
            } else {
                crate::newgrf_spritegroup::int_remainder(sprite_groups, src1 as i32, src2 as i32)
                    as u32
            }
        }

        _ => return None,
    })
}

/// `ParamSet`: Action 0x0D, set parameter.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps`, the loader's statics and the rail type table (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the uint8_t, uint16_t, int32_t and int conversions of ParamSet (newgrf/newgrf_actd.cpp)"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, ParamSet (newgrf/newgrf_actd.cpp)"
)]
pub(crate) fn param_set(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <0D> <target> <operation> <source1> <source2> [<data>]
    //
    // B target        parameter number where result is stored
    // B operation     operation to perform, see below
    // B source1       first source operand
    // B source2       second source operand
    // D data          data to use in the calculation, not necessary
    //                 if both source1 and source2 refer to actual parameters
    //
    // Operations
    // 00      Set parameter equal to source1
    // 01      Addition, source1 + source2
    // 02      Subtraction, source1 - source2
    // 03      Unsigned multiplication, source1 * source2 (both unsigned)
    // 04      Signed multiplication, source1 * source2 (both signed)
    // 05      Unsigned bit shift, source1 by source2 (source2 taken to be a
    //         signed quantity; left shift if positive and right shift if
    //         negative, source1 is unsigned)
    // 06      Signed bit shift, source1 by source2
    //         (source2 like in 05, and source1 as well)

    let gps = cur_gps();
    let target = buf.read_byte()?;
    let mut oper = buf.read_byte()?;
    let mut src1 = u32::from(buf.read_byte()?);
    let mut src2 = u32::from(buf.read_byte()?);

    let mut data = 0;
    if buf.remaining() >= 4 {
        data = buf.read_dword()?;
    }

    // You can add 80 to the operation to make it apply only if the target is not defined yet.
    // In this respect, a parameter is taken to be defined if any of the following applies:
    // - it has been set to any value in the newgrf(w).cfg parameter list
    // - it OR A PARAMETER WITH HIGHER NUMBER has been set to any value by an earlier action D
    if has_bit(oper, 7) {
        if target < 0x80 && usize::from(target) < cur_grffile(s).param_size() {
            grf_msg!(7, "ParamSet: Param {} already defined, skipping", target);
            return Ok(());
        }

        oper = gb(u32::from(oper), 0, 7) as u8;
    }

    if src2 == 0xFE {
        if gb(data, 0, 8) == 0xFF {
            if data == 0x0000_FFFF {
                // Patch variables
                src1 = get_patch_variable(s, src1 as u8);
            } else {
                // GRF Resource Management
                let op = src1 as u8;
                let feature = GrfSpecFeature::from_underlying(gb(data, 8, 8) as u8);
                let count = gb(data, 16, 16) as u16;

                // SAFETY: The module's contract; each access ends with its statement.
                let stage = unsafe { (*gps).stage };
                if stage == GrfLoadingStage::GLS_RESERVE {
                    if feature == GrfSpecFeature::GSF_GLOBALVAR {
                        // General sprites
                        if op == 0 {
                            // Check if the allocated sprites will fit below the original sprite
                            // limit
                            // SAFETY: The module's contract; the access ends with its statement.
                            if unsafe { (*gps).spriteid }.wrapping_add(u32::from(count)) >= 16384 {
                                grf_msg!(
                                    0,
                                    "ParamSet: GRM: Unable to allocate {} sprites; try changing NewGRF order",
                                    count
                                );
                                disable_grf(STR_NEWGRF_ERROR_GRM_FAILED, None);
                                return Ok(());
                            }

                            // Reserve space at the current sprite ID
                            grf_msg!(
                                4,
                                "ParamSet: GRM: Allocated {} sprites at {}",
                                count,
                                // SAFETY: The module's contract; the access ends with its statement.
                                unsafe { (*gps).spriteid }
                            );
                            let location = GRFLocation {
                                grfid: cur_grffile(s).grfid(),
                                // SAFETY: The module's contract; the access ends with its statement.
                                nfoline: unsafe { (*gps).nfo_line },
                            };
                            // SAFETY: The module's contract; the borrow ends with the
                            // statement.
                            unsafe { &mut *GRM_SPRITES.get() }
                                .insert(location, (unsafe { (*gps).spriteid }, count));
                            // SAFETY: The module's contract; the access ends with its statement.
                            unsafe {
                                (*gps).spriteid = (*gps).spriteid.wrapping_add(u32::from(count));
                            }
                        }
                    }
                    // Ignore GRM result during reservation
                    src1 = 0;
                } else if stage == GrfLoadingStage::GLS_ACTIVATION {
                    match feature {
                        GrfSpecFeature::GSF_TRAINS
                        | GrfSpecFeature::GSF_ROADVEHICLES
                        | GrfSpecFeature::GSF_SHIPS
                        | GrfSpecFeature::GSF_AIRCRAFT => {
                            if s.shared().settings().dynamic_engines() {
                                // GRM does not apply for dynamic engine allocation.
                                match op {
                                    2 | 3 => {
                                        src1 = cur_grffile(s).get_param(u32::from(target));
                                    }

                                    _ => src1 = 0,
                                }
                            } else {
                                let engine = s.engine();
                                let vt = VehicleType::from_underlying(feature.to_underlying());
                                // SAFETY: `_engine_offsets[feature]` is an index into
                                // `_grm_engines`, as the original's span begins there.
                                let grm = unsafe {
                                    (*GRM_ENGINES.get())
                                        .as_mut_ptr()
                                        .add(usize::from(engine.engine_offsets(vt)))
                                };
                                src1 = perform_grm(
                                    s,
                                    grm,
                                    usize::from(engine.engine_counts(vt)),
                                    count,
                                    op,
                                    target,
                                    "vehicles",
                                );
                                // SAFETY: The module's contract; the access ends with its statement.
                                if unsafe { (*gps).skip_sprites } == -1 {
                                    return Ok(());
                                }
                            }
                        }

                        // General sprites
                        GrfSpecFeature::GSF_GLOBALVAR => match op {
                            0 => {
                                // Return space reserved during reservation stage
                                let location = GRFLocation {
                                    grfid: cur_grffile(s).grfid(),
                                    // SAFETY: The module's contract; the access ends with its statement.
                                    nfoline: unsafe { (*gps).nfo_line },
                                };
                                // SAFETY: The module's contract; the borrow ends with the
                                // statement.
                                src1 = unsafe { &mut *GRM_SPRITES.get() }
                                    .entry(location)
                                    .or_default()
                                    .0;
                                grf_msg!(
                                    4,
                                    "ParamSet: GRM: Using pre-allocated sprites at {}",
                                    src1
                                );
                            }

                            // SAFETY: The module's contract; the access ends with its statement.
                            1 => src1 = unsafe { (*gps).spriteid },

                            _ => {
                                grf_msg!(
                                    1,
                                    "ParamSet: GRM: Unsupported operation {} for general sprites",
                                    op
                                );
                                return Ok(());
                            }
                        },

                        // Cargo
                        GrfSpecFeature::GSF_CARGOES => {
                            // There are two ranges: one for cargo IDs and one for cargo bitmasks
                            // SAFETY: The module's contract: the raw window covers the static.
                            let grm = unsafe { (*GRM_CARGOES.get()).as_mut_ptr() };
                            src1 = perform_grm(
                                s,
                                grm,
                                CargoType::NUM_CARGO.base() as usize * 2,
                                count,
                                op,
                                target,
                                "cargoes",
                            );
                            // SAFETY: The module's contract; the access ends with its statement.
                            if unsafe { (*gps).skip_sprites } == -1 {
                                return Ok(());
                            }
                        }

                        _ => {
                            grf_msg!(
                                1,
                                "ParamSet: GRM: Unsupported feature 0x{:X}",
                                feature.to_underlying()
                            );
                            return Ok(());
                        }
                    }
                } else {
                    // Ignore GRM during initialization
                    src1 = 0;
                }
            }
        } else {
            // Read another GRF File's parameter
            // SAFETY: The module's contract: a non-null file is live.
            let file =
                unsafe { GRFFileRef::new(s.shared(), crate::newgrf::get_file_by_grfid(data)) };
            let c = NonNull::new(crate::newgrf_config::get_grf_config(data, u32::MAX));
            // SAFETY: The module's contract: each config is live; each read ends with its
            // statement.
            if let Some(config) = c
                // SAFETY: The module's contract; the access ends with its statement.
                && unsafe { (*config.as_ptr()).flags.test(GRFConfigFlag::Static) }
                // SAFETY: The module's contract; the access ends with its statement.
                && !unsafe { (*(*gps).grfconfig).flags.test(GRFConfigFlag::Static) }
                && (s.finance.networking)()
            {
                // Disable the read GRF if it is a static NewGRF.
                disable_static_new_grf_influencing_non_static_new_grfs(config);
                src1 = 0;
            } else if let (Some(file), Some(c)) = (file, c)
                // SAFETY: The module's contract; the access ends with its statement.
                && unsafe { (*c.as_ptr()).status } != GRFStatus::GCS_DISABLED
            {
                if src1 == 0xFE {
                    // SAFETY: The module's contract; the access ends with its statement.
                    src1 = unsafe { (*c.as_ptr()).version };
                } else {
                    src1 = file.get_param(src1);
                }
            } else {
                src1 = 0;
            }
        }
    } else {
        // The source1 and source2 operands refer to the grf parameter number like in action 6
        // and 7.  In addition, they can refer to the special variables available in action 7,
        // or they can be FF to use the value of <data>.  If referring to parameters that are
        // undefined, a value of 0 is used instead.
        src1 = if src1 == 0xFF {
            data
        } else {
            get_param_val(s, src1 as u8, None)
        };
        src2 = if src2 == 0xFF {
            data
        } else {
            get_param_val(s, src2 as u8, None)
        };
    }

    let Some(res) = param_set_operation(|| s.shared().sprite_groups(), oper, src1, src2) else {
        grf_msg!(0, "ParamSet: Unknown operation {}, skipping", oper);
        return Ok(());
    };

    match target {
        // Y-Offset for train sprites
        0x8E => cur_grffile(s).set_traininfo_vehicle_pitch(res as i32),

        // Rail track type cost factors
        0x8F => {
            let rail = s.types().rail();
            let set = |rt: RailType, value: u32| {
                (rail.set_cost_multiplier)((rail.spec)(rt), value as u16);
            };
            set(RailType::RAILTYPE_RAIL, gb(res, 0, 8));
            if s.shared().settings().disable_elrails() {
                set(RailType::RAILTYPE_ELECTRIC, gb(res, 0, 8));
                set(RailType::RAILTYPE_MONO, gb(res, 8, 8));
            } else {
                set(RailType::RAILTYPE_ELECTRIC, gb(res, 8, 8));
                set(RailType::RAILTYPE_MONO, gb(res, 16, 8));
            }
            set(RailType::RAILTYPE_MAGLEV, gb(res, 16, 8));
        }

        // not implemented
        // 0x93: Tile refresh offset to left -- Intended to allow support for larger sprites,
        //       not necessary for OTTD
        // 0x94: Tile refresh offset to right
        // 0x95: Tile refresh offset upwards
        // 0x96: Tile refresh offset downwards
        // 0x97: Snow line height -- Better supported by feature 8 property 10h (snow line
        //       table) TODO: implement by filling the entire snow line table with the given
        //       value
        // 0x99: Global ID offset -- Not necessary since IDs are remapped automatically
        0x93..=0x97 | 0x99 => {
            grf_msg!(
                7,
                "ParamSet: Skipping unimplemented target 0x{:02X}",
                target
            );
        }

        // Miscellaneous GRF features
        0x9E => {
            let mut bits = GrfMiscBits::from_base(res as u8);

            // Set train list engine width
            cur_grffile(s).set_traininfo_vehicle_width(
                if bits.test(GrfMiscBit::TrainWidth32Pixels) {
                    VEHICLEINFO_FULL_VEHICLE_WIDTH
                } else {
                    TRAININFO_DEFAULT_VEHICLE_WIDTH
                },
            );
            // Remove the local flags from the global flags
            bits.reset(GrfMiscBit::TrainWidth32Pixels);

            // Only copy safe bits for static grfs
            // SAFETY: The module's contract; the access ends with its statement.
            if unsafe { (*(*gps).grfconfig).flags.test(GRFConfigFlag::Static) } {
                let safe_bits = GrfMiscBits::from_element(GrfMiscBit::SecondRockyTileSet);

                let mut misc_grf_features = crate::newgrf::misc_grf_features();
                misc_grf_features.reset_all(safe_bits);
                crate::newgrf::set_misc_grf_features(misc_grf_features);
                let mut misc_grf_features = crate::newgrf::misc_grf_features();
                misc_grf_features.set_all(bits & safe_bits);
                crate::newgrf::set_misc_grf_features(misc_grf_features);
            } else {
                crate::newgrf::set_misc_grf_features(bits);
            }
        }

        // locale-dependent settings
        0x9F => grf_msg!(
            7,
            "ParamSet: Skipping unimplemented target 0x{:02X}",
            target
        ),

        _ => {
            if target < 0x80 {
                let grffile = cur_grffile(s);
                // Resize (and fill with zeroes) if needed.
                if usize::from(target) >= grffile.param_size() {
                    grffile.param_resize(usize::from(target) + 1);
                }
                grffile.set_param(usize::from(target), res);
            } else {
                grf_msg!(7, "ParamSet: Skipping unknown target 0x{:02X}", target);
            }
        }
    }
    Ok(())
}

/// `SafeGRFInhibit`: Action 0x0E (`GLS_SAFETYSCAN`).
#[allow(unsafe_code, reason = "a field of `_cur_gps` (the module's contract)")]
fn safe_grf_inhibit(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <0E> <num> <grfids...>
    //
    // B num           Number of GRFIDs that follow
    // D grfids        GRFIDs of the files to deactivate

    let num = buf.read_byte()?;

    for _ in 0..num {
        let grfid = buf.read_dword()?;

        // GRF is unsafe it if tries to deactivate other GRFs
        // SAFETY: The module's contract.
        if grfid != unsafe { (*cur_grfconfig()).ident.grfid } {
            grf_unsafe();
            return Ok(());
        }
    }
    Ok(())
}

/// `GRFInhibit`: Action 0x0E.
#[allow(unsafe_code, reason = "a field of `_cur_gps` (the module's contract)")]
fn grf_inhibit(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <0E> <num> <grfids...>
    //
    // B num           Number of GRFIDs that follow
    // D grfids        GRFIDs of the files to deactivate

    let num = buf.read_byte()?;

    for _ in 0..num {
        let grfid = buf.read_dword()?;
        let file = NonNull::new(crate::newgrf_config::get_grf_config(grfid, u32::MAX));

        // Unset activation flag
        // SAFETY: The module's contract; each access ends with its statement.
        if let Some(file) = file
            && file.as_ptr() != unsafe { (*cur_gps()).grfconfig }
        {
            grf_msg!(
                2,
                "GRFInhibit: Deactivating file '{}'",
                // SAFETY: The config is live during the message.
                Bytes(unsafe { filename_view(file.as_ptr()).bytes() })
            );
            let error = disable_grf(STR_NEWGRF_ERROR_FORCEFULLY_DISABLED, Some(file));
            set_data_to_name(error, cur_grfconfig());
        }
    }
    Ok(())
}

/// `DefineGotoLabel`: Action 0x10, define goto label.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the labels' static (the module's contract)"
)]
fn define_goto_label(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <10> <label> [<comment>]
    //
    // B label      The label to define
    // V comment    Optional comment - ignored

    let nfo_label = buf.read_byte()?;

    let gps = cur_gps();
    // SAFETY: The module's contract; each access and the labels' borrow end with their
    // statement.
    let label = GRFLabel {
        label: nfo_label,
        nfo_line: unsafe { (*gps).nfo_line },
        pos: (s.get_pos)(unsafe { (*gps).file }),
    };
    unsafe { &mut *LABELS.get() }
        .entry(cur_grffile(s).as_ptr() as usize)
        .or_default()
        .push(label);

    grf_msg!(
        2,
        "DefineGotoLabel: GOTO target with label 0x{:02X}",
        nfo_label
    );
    Ok(())
}

/// `IsGRMReservedSprite`: check if a sprite ID range is within the GRM reversed range for the
/// currently loading `NewGRF`. Returns true iff the `NewGRF` has reserved a range equal to or
/// greater than the provided range.
#[allow(unsafe_code, reason = "the loader's static (the module's contract)")]
pub(crate) fn is_grm_reserved_sprite(
    s: &Services,
    first_sprite: SpriteID,
    num_sprites: u16,
) -> bool {
    let grfid = cur_grffile(s).grfid();
    // SAFETY: The module's contract; the borrow ends with the loop, which calls nothing.
    for (location, &(sprite, count)) in unsafe { &*GRM_SPRITES.get() } {
        if location.grfid != grfid {
            continue;
        }
        if sprite <= first_sprite
            && sprite.wrapping_add(u32::from(count))
                >= first_sprite.wrapping_add(u32::from(num_sprites))
        {
            return true;
        }
    }
    false
}

/// `InvokeGrfActionHandler::Invoke`: the handler of `action` in `stage`, `funcs` with each
/// action's `switch (stage)`. The stages the original fills with empty handlers share one
/// arm; any other stage takes the switch's `NOT_REACHED`.
#[allow(
    unsafe_code,
    reason = "the unfinished files' action bodies (the module's contract)"
)]
fn invoke_grf_action_handler(
    s: &Services,
    action: u8,
    stage: GrfLoadingStage,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    use GrfLoadingStage as G;
    // Must be listed in action order: 0x00 to 0x14.
    if action > 0x14 {
        grf_msg!(
            7,
            "DecodeSpecialSprite: Skipping unknown action 0x{:02X}",
            action
        );
        return Ok(());
    }
    grf_msg!(
        7,
        "DecodeSpecialSprite: Handling action 0x{:02X} in stage {}",
        action,
        stage.to_underlying()
    );
    match (action, stage) {
        (0x00, G::GLS_SAFETYSCAN) => crate::newgrf_act0::safe_change_info(buf),
        (0x00, G::GLS_RESERVE) => crate::newgrf_act0::reserve_change_info(s, buf),
        (0x00, G::GLS_ACTIVATION) => crate::newgrf_act0::feature_change_info(s, buf),
        (0x01, G::GLS_ACTIVATION) => crate::newgrf_act1::new_sprite_set(s, buf),
        (
            0x01,
            G::GLS_FILESCAN | G::GLS_SAFETYSCAN | G::GLS_LABELSCAN | G::GLS_INIT | G::GLS_RESERVE,
        ) => crate::newgrf_act1::skip_act1(buf),
        (0x02, G::GLS_ACTIVATION) => crate::newgrf_act2::new_sprite_group(s, buf),
        (0x03 | 0x0F | 0x11, G::GLS_SAFETYSCAN) => {
            grf_unsafe();
            Ok(())
        }
        (0x03, G::GLS_ACTIVATION) => crate::newgrf_act3::loading::feature_map_sprite_group(s, buf),
        (0x04, G::GLS_ACTIVATION) => crate::newgrf_text::actions::feature_new_name(s, buf),
        (0x05, G::GLS_ACTIVATION) => crate::newgrf_act5::graphics_new(s, buf),
        (
            0x05,
            G::GLS_FILESCAN | G::GLS_SAFETYSCAN | G::GLS_LABELSCAN | G::GLS_INIT | G::GLS_RESERVE,
        ) => crate::newgrf_act5::skip_act5(buf),
        (0x06, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => cfg_apply(s, buf),
        (0x07, G::GLS_RESERVE | G::GLS_ACTIVATION)
        | (0x09, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => skip_if(s, buf),
        (0x08, G::GLS_FILESCAN) => scan_info(s, buf),
        (0x08, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => grf_info(s, buf),
        (0x0A, G::GLS_ACTIVATION) => crate::newgrf_acta::sprite_replace(s, buf),
        (
            0x0A,
            G::GLS_FILESCAN | G::GLS_SAFETYSCAN | G::GLS_LABELSCAN | G::GLS_INIT | G::GLS_RESERVE,
        ) => crate::newgrf_acta::skip_act_a(buf),
        (0x0B, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => {
            crate::newgrf_actb::grf_load_error(s, buf)
        }
        (0x0C, G::GLS_INIT | G::GLS_ACTIVATION) => {
            crate::newgrf_actc::grf_comment(buf);
            Ok(())
        }
        (0x0D, G::GLS_SAFETYSCAN) => safe_param_set(buf),
        (0x0D, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => param_set(s, buf),
        (0x0E, G::GLS_SAFETYSCAN) => safe_grf_inhibit(buf),
        (0x0E, G::GLS_INIT | G::GLS_RESERVE | G::GLS_ACTIVATION) => grf_inhibit(buf),
        // SAFETY: The module's contract.
        (0x0F, G::GLS_INIT) => unsafe { crate::newgrf_townname::feature_town_name(s, buf) },
        (0x10, G::GLS_LABELSCAN) => define_goto_label(s, buf),
        (0x11, G::GLS_FILESCAN | G::GLS_LABELSCAN | G::GLS_RESERVE) => {
            crate::newgrf_act11::skip_act11(buf)
        }
        (0x11, G::GLS_INIT | G::GLS_ACTIVATION) => crate::newgrf_act11::grf_sound(s, buf),
        (0x12, G::GLS_ACTIVATION) => crate::newgrf_act12::load_font_glyph(s, buf),
        (
            0x12,
            G::GLS_FILESCAN | G::GLS_SAFETYSCAN | G::GLS_LABELSCAN | G::GLS_INIT | G::GLS_RESERVE,
        ) => crate::newgrf_act12::skip_act12(buf),
        (0x13, G::GLS_ACTIVATION) => crate::newgrf_text::actions::translate_grf_strings(s, buf),
        (0x14, G::GLS_FILESCAN) => crate::newgrf_act14::static_grf_info(s, buf),
        // The empty handlers of the six stages.
        (
            _,
            G::GLS_FILESCAN
            | G::GLS_SAFETYSCAN
            | G::GLS_LABELSCAN
            | G::GLS_INIT
            | G::GLS_RESERVE
            | G::GLS_ACTIVATION,
        ) => Ok(()),
        _ => crate::services_assert::not_reached(),
    }
}

/// `DecodeSpecialSprite`: here we perform initial decoding of some special sprites (as are
/// they described at <http://www.ttdpatch.net/src/newgrf.txt>, but this is only a very partial
/// implementation yet).
///
/// XXX: We consider GRF files trusted. It would be trivial to exploit OTTD by a crafted
/// invalid GRF file. We should tell that to the user somehow, or better make this more robust
/// in the future.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the overrides' static (the module's contract)"
)]
fn decode_special_sprite(s: &Services, allocator: &mut Vec<u8>, num: u32, stage: GrfLoadingStage) {
    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    let location = GRFLocation {
        grfid: unsafe { (*(*gps).grfconfig).ident.grfid },
        nfoline: unsafe { (*gps).nfo_line },
    };
    // The override's bytes stay in place until `AfterLoadGRFs` clears the map, and no action
    // inserts at this pseudo sprite's own line.
    let preloaded = unsafe { &*GRF_LINE_TO_ACTION6_SPRITE_OVERRIDE.get() }
        .get(&location)
        .map(|it| (it.as_ptr(), it.len()));
    let buf = if let Some((data, size)) = preloaded {
        // Use the preloaded sprite data.
        native_assert!(size == num as usize);
        grf_msg!(7, "DecodeSpecialSprite: Using preloaded pseudo sprite data");

        // Skip the real (original) content of this action.
        (s.seek_to)(unsafe { (*gps).file }, num as usize, SEEK_CUR);
        data
    } else {
        // No preloaded sprite to work with; read the pseudo sprite content.
        if allocator.len() < num as usize {
            allocator.resize(num as usize, 0);
        }
        (s.read_block)(unsafe { (*gps).file }, allocator.as_mut_ptr(), num as usize);
        allocator.as_ptr()
    };

    // SAFETY: `buf` holds `num` bytes, live until this body returns.
    let mut br = unsafe { ByteReader::new(buf, num as usize) };

    let result = br.read_byte().and_then(|action| {
        if action == 0xFF {
            grf_msg!(2, "DecodeSpecialSprite: Unexpected data block, skipping");
        } else if action == 0xFE {
            grf_msg!(2, "DecodeSpecialSprite: Unexpected import block, skipping");
        } else {
            return invoke_grf_action_handler(s, action, stage, &mut br);
        }
        Ok(())
    });
    if result.is_err() {
        grf_msg!(
            1,
            "DecodeSpecialSprite: Tried to read past end of pseudo-sprite data"
        );
        disable_grf(STR_NEWGRF_ERROR_READ_BOUNDS, None);
    }
}

/// `AutoRestoreBackup` of `_cur_gps.file` and `_cur_gps.grfconfig`: restores both when
/// dropped, on every return of `LoadNewGRFFileFromFile`.
struct RestoreFileAndConfig {
    file: *mut SpriteFile,
    grfconfig: *mut GRFConfig,
}

#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
impl Drop for RestoreFileAndConfig {
    fn drop(&mut self) {
        // SAFETY: The module's contract. `cur_config` is destroyed before `cur_file`.
        unsafe {
            (*cur_gps()).grfconfig = self.grfconfig;
            (*cur_gps()).file = self.file;
        }
    }
}

/// `LoadNewGRFFileFromFile`: load a particular `NewGRF` from a `SpriteFile`. `config` is the
/// configuration of the to be loaded `NewGRF`, `stage` the loading stage of the `NewGRF` and
/// `file` the file to load the GRF data from.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint16_t size SkipSpriteData takes from LoadNewGRFFileFromFile (newgrf.cpp)"
)]
fn load_new_grf_file_from_file(
    s: &Services,
    config: *mut GRFConfig,
    stage: GrfLoadingStage,
    file: *mut SpriteFile,
) {
    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    let _restore = RestoreFileAndConfig {
        file: unsafe { (*gps).file },
        grfconfig: unsafe { (*gps).grfconfig },
    };
    unsafe {
        (*gps).file = file;
        (*gps).grfconfig = config;
    }

    debug!(
        grf,
        2,
        "LoadNewGRFFile: Reading NewGRF-file '{}'",
        Bytes(unsafe { filename_view(config).bytes() })
    );

    let grf_container_version = (s.get_container_version)(file);
    if grf_container_version == 0 {
        debug!(grf, 7, "LoadNewGRFFile: Custom .grf has invalid format");
        return;
    }

    if stage == GrfLoadingStage::GLS_INIT || stage == GrfLoadingStage::GLS_ACTIVATION {
        // We need the sprite offsets in the init stage for NewGRF sounds and in the activation
        // stage for real sprites.
        (s.read_grf_sprite_offsets)(file);
    } else {
        // Skip sprite section offset if present.
        if grf_container_version >= 2 {
            (s.read_dword)(file);
        }
    }

    if grf_container_version >= 2 {
        // Read compression value.
        let compression = (s.read_byte)(file);
        if compression != 0 {
            debug!(grf, 7, "LoadNewGRFFile: Unsupported compression format");
            return;
        }
    }

    // Skip the first sprite; we don't care about how many sprites this does contain; newest
    // TTDPatches and George's longvehicles don't neither, apparently.
    let read_num = || {
        if grf_container_version >= 2 {
            (s.read_dword)(file)
        } else {
            u32::from((s.read_word)(file))
        }
    };
    let mut num = read_num();
    if num == 4 && (s.read_byte)(file) == 0xFF {
        (s.read_dword)(file);
    } else {
        debug!(grf, 7, "LoadNewGRFFile: Custom .grf has invalid format");
        return;
    }

    GrfProcessingState::clear_data_for_next_file();

    let mut allocator = Vec::new();

    loop {
        num = read_num();
        if num == 0 {
            break;
        }
        let r#type = (s.read_byte)(file);
        unsafe { (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1) };

        if r#type == 0xFF {
            if unsafe { (*gps).skip_sprites } == 0 {
                // Limit the special sprites to 1 MiB.
                if num > 1024 * 1024 {
                    grf_msg!(0, "LoadNewGRFFile: Unexpectedly large sprite, disabling");
                    disable_grf(STR_NEWGRF_ERROR_UNEXPECTED_SPRITE, None);
                    break;
                }

                decode_special_sprite(s, &mut allocator, num, stage);

                // Stop all processing if we are to skip the remaining sprites
                if unsafe { (*gps).skip_sprites } == -1 {
                    break;
                }

                continue;
            }
            (s.skip_bytes)(file, num as usize);
        } else {
            if unsafe { (*gps).skip_sprites } == 0 {
                grf_msg!(0, "LoadNewGRFFile: Unexpected sprite, disabling");
                disable_grf(STR_NEWGRF_ERROR_UNEXPECTED_SPRITE, None);
                break;
            }

            if grf_container_version >= 2 && r#type == 0xFD {
                // Reference to data section. Container version >= 2 only.
                (s.skip_bytes)(file, num as usize);
            } else {
                (s.skip_bytes)(file, 7);
                (s.skip_sprite_data)(file, r#type, num.wrapping_sub(8) as u16);
            }
        }

        if unsafe { (*gps).skip_sprites } > 0 {
            unsafe { (*gps).skip_sprites -= 1 };
        }
    }
}

/// `LoadNewGRFFile`: load a particular `NewGRF`. `config` is the configuration of the to be
/// loaded `NewGRF`, `stage` the loading stage of the `NewGRF`, `subdir` the sub directory to
/// find the `NewGRF` in. `temporary` is set when the `NewGRF`/sprite file is to be loaded
/// temporarily and should be closed immediately, contrary to loading the `SpriteFile` and
/// having it cached by the `SpriteCache`; the temporary file lives in this frame, as the
/// original's local `std::optional<SpriteFile>` does.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn load_new_grf_file(
    s: &Services,
    config: *mut GRFConfig,
    stage: GrfLoadingStage,
    subdir: Subdirectory,
    temporary: bool,
) {
    // A .grf file is activated only if it was active when the game was
    // started.  If a game is loaded, only its active .grfs will be
    // reactivated, unless "loadallgraphics on" is used.  A .grf file is
    // considered active if its action 8 has been processed, i.e. its
    // action 8 hasn't been skipped using an action 7.
    //
    // During activation, only actions 0, 1, 2, 3, 4, 5, 7, 8, 9, 0A and 0B are
    // carried out.  All others are ignored, because they only need to be
    // processed once at initialization.
    if stage != GrfLoadingStage::GLS_FILESCAN
        && stage != GrfLoadingStage::GLS_SAFETYSCAN
        && stage != GrfLoadingStage::GLS_LABELSCAN
    {
        // SAFETY: The config's name is live during the lookup, which makes no call.
        let file = crate::newgrf::get_file_by_filename(unsafe { filename_view(config).bytes() });
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe { (*cur_gps()).grffile = file };
        // SAFETY: The module's contract; the access ends with its statement.
        if unsafe { (*cur_gps()).grffile }.is_null() {
            // SAFETY: The config is live during the message.
            let name = unsafe { filename_view(config).bytes() };
            let message =
                crate::debug::format(format_args!("File '{}' lost in cache.\n", Bytes(name)));
            (s.user_error)(message.as_ptr(), message.len());
        }
        // SAFETY: As above.
        if stage == GrfLoadingStage::GLS_RESERVE
            // SAFETY: The module's contract; the access ends with its statement.
            && unsafe { (*config).status } != GRFStatus::GCS_INITIALISED
        {
            return;
        }
        if stage == GrfLoadingStage::GLS_ACTIVATION
            // SAFETY: The module's contract; the access ends with its statement.
            && !unsafe { (*config).flags.test(GRFConfigFlag::Reserved) }
        {
            return;
        }
    }

    // SAFETY: As above.
    let needs_palette_remap =
        unsafe { (*config).palette } & GRFPalette::GRFP_USE_MASK.to_underlying() != 0;
    // The config's name is live while the leaf builds the file, which copies it.
    let filename = filename_view(config);
    if temporary {
        let mut temporary_file = TemporarySpriteFile {
            storage: [MaybeUninit::uninit(); 1024],
        };
        let file = (s.open_temporary)(
            filename.data,
            filename.size,
            subdir,
            needs_palette_remap,
            &raw mut temporary_file,
        );
        load_new_grf_file_from_file(s, config, stage, file);
        (s.close_temporary)(&raw mut temporary_file);
    } else {
        let file = (s.open_cached)(filename.data, filename.size, subdir, needs_palette_remap);
        load_new_grf_file_from_file(s, config, stage, file);
    }
}

/// `ActivateOldShore`: relocates the old shore sprites at new positions.
///
/// 1. If shore sprites are neither loaded by `Action5` nor `ActionA`, the extra sprites from
///    openttd(w/d).grf are used. (`SHORE_REPLACE_ONLY_NEW`)
/// 2. If a newgrf replaces some shore sprites by `ActionA`. The (maybe also replaced) grass tiles
///    are used for corner shores. (`SHORE_REPLACE_ACTION_A`)
/// 3. If a newgrf replaces shore sprites by `Action5` any shore replacement by `ActionA` has no
///    effect. (`SHORE_REPLACE_ACTION_5`)
fn activate_old_shore(s: &Services) {
    // Use default graphics, if no shore sprites were loaded.
    // Should not happen, as the base set's extra grf should include some.
    if crate::newgrf::shore() == ShoreReplacement::SHORE_REPLACE_NONE {
        crate::newgrf::set_shore(ShoreReplacement::SHORE_REPLACE_ACTION_A);
    }

    if crate::newgrf::shore() != ShoreReplacement::SHORE_REPLACE_ACTION_5 {
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 1, SPR_SHORE_BASE + 1); // SLOPE_W
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 2, SPR_SHORE_BASE + 2); // SLOPE_S
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 6, SPR_SHORE_BASE + 3); // SLOPE_SW
        (s.dup_sprite)(SPR_ORIGINALSHORE_START, SPR_SHORE_BASE + 4); // SLOPE_E
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 4, SPR_SHORE_BASE + 6); // SLOPE_SE
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 3, SPR_SHORE_BASE + 8); // SLOPE_N
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 7, SPR_SHORE_BASE + 9); // SLOPE_NW
        (s.dup_sprite)(SPR_ORIGINALSHORE_START + 5, SPR_SHORE_BASE + 12); // SLOPE_NE
    }

    if crate::newgrf::shore() == ShoreReplacement::SHORE_REPLACE_ACTION_A {
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 16, SPR_SHORE_BASE); // SLOPE_STEEP_S
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 17, SPR_SHORE_BASE + 5); // SLOPE_STEEP_W
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 7, SPR_SHORE_BASE + 7); // SLOPE_WSE
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 15, SPR_SHORE_BASE + 10); // SLOPE_STEEP_N
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 11, SPR_SHORE_BASE + 11); // SLOPE_NWS
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 13, SPR_SHORE_BASE + 13); // SLOPE_ENW
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 14, SPR_SHORE_BASE + 14); // SLOPE_SEN
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 18, SPR_SHORE_BASE + 15); // SLOPE_STEEP_E

        // XXX - SLOPE_EW, SLOPE_NS are currently not used.
        //       If they would be used somewhen, then these grass tiles will most like not look as needed
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 5, SPR_SHORE_BASE + 16); // SLOPE_EW
        (s.dup_sprite)(SPR_FLAT_GRASS_TILE + 10, SPR_SHORE_BASE + 17); // SLOPE_NS
    }
}

/// `ActivateOldTramDepot`: relocate the old tram depot sprites to the new position, if no new
/// ones were loaded.
fn activate_old_tram_depot(s: &Services) {
    if crate::newgrf::tram() == TramReplacement::TRAMWAY_REPLACE_DEPOT_WITH_TRACK {
        (s.dup_sprite)(SPR_ROAD_DEPOT, SPR_TRAMWAY_DEPOT_NO_TRACK); // use road depot graphics for "no tracks"
        (s.dup_sprite)(
            SPR_TRAMWAY_DEPOT_WITH_TRACK + 1,
            SPR_TRAMWAY_DEPOT_NO_TRACK + 1,
        );
        (s.dup_sprite)(SPR_ROAD_DEPOT + 2, SPR_TRAMWAY_DEPOT_NO_TRACK + 2); // use road depot graphics for "no tracks"
        (s.dup_sprite)(
            SPR_TRAMWAY_DEPOT_WITH_TRACK + 3,
            SPR_TRAMWAY_DEPOT_NO_TRACK + 3,
        );
        (s.dup_sprite)(
            SPR_TRAMWAY_DEPOT_WITH_TRACK + 4,
            SPR_TRAMWAY_DEPOT_NO_TRACK + 4,
        );
        (s.dup_sprite)(
            SPR_TRAMWAY_DEPOT_WITH_TRACK + 5,
            SPR_TRAMWAY_DEPOT_NO_TRACK + 5,
        );
    }
}

/// `AddBadgeToSpecs`: add the badge `badge`, of global ID `index`, to each spec of
/// `count` slots that `get` returns, through the spec type's native badge list `badge_list`,
/// and mark the badge as used by `feature` for each spec it is added to.
fn add_badge_to_specs<S>(
    shared: &crate::services::Services,
    count: usize,
    get: impl Fn(usize) -> *mut S,
    badge_list: extern "C" fn(*mut S) -> *mut crate::newgrf_specs::BadgeList,
    feature: GrfSpecFeature,
    badge: *mut crate::newgrf_badge::Badge,
    index: crate::newgrf_badge_type::BadgeID,
) {
    for id in 0..count {
        let spec = get(id);
        if spec.is_null() {
            continue;
        }
        (shared.badge_list_push_back)(badge_list(spec), index.base());
        add_badge_features(badge, GrfSpecFeatures::from_elements(&[feature]));
    }
}

/// `badge.features.Set(features)` of the live badge `badge`, one field-sized load and store.
#[expect(unsafe_code, reason = "field-sized accesses of the live badge")]
fn add_badge_features(badge: *mut crate::newgrf_badge::Badge, features: GrfSpecFeatures) {
    let mut current = crate::raw_field::read_field!(badge, features);
    current.set_all(features);
    crate::raw_field::write_field!(badge, features, current);
}

/// `FinaliseBadges`: finish up applying badges to things.
///
/// Each file's badge is looked up once and kept as a raw pointer through the file's work: no
/// push creates a badge, so the badge vector does not move, and every write is a field-sized
/// store through the pointer.
#[expect(
    unsafe_code,
    reason = "a handle over each live file (the module's contract)"
)]
fn finalise_badges(s: &Services) {
    use crate::newgrf_badge::{apply_badge_features_to_class_badges, get_badge_by_label};
    let shared = s.shared();
    let specs = shared.specs();
    for index in 0..crate::newgrf::grf_files_size() {
        let file = crate::newgrf::grf_file_at(index);
        // SAFETY: The module's contract: the file is live, and only the handle reaches it.
        let grffile = unsafe { GRFFileRef::of(shared, file) };
        let label =
            crate::debug::format(format_args!("newgrf/{:08x}", grffile.grfid().swap_bytes()));
        let badge = get_badge_by_label(&label);
        if badge.is_null() {
            continue;
        }
        let badge_index = crate::raw_field::read_field!(badge, index);

        add_badge_features(
            badge,
            crate::engine_loading::finalise_file_badges(s.engine(), file, badge_index),
        );

        add_badge_to_specs(
            shared,
            grffile.stations_size(),
            |id| grffile.stations_get(id),
            specs.station().badge_list,
            GrfSpecFeature::GSF_STATIONS,
            badge,
            badge_index,
        );
        if crate::house_definition::add_badge_to_house_specs(grffile, badge_index) {
            add_badge_features(
                badge,
                GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_HOUSES]),
            );
        }
        // SAFETY: The module's contract.
        if unsafe { crate::industrytype::add_badge_to_specs(file, false, badge_index) } {
            add_badge_features(
                badge,
                GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_INDUSTRIES]),
            );
        }
        // SAFETY: The module's contract.
        if unsafe { crate::industrytype::add_badge_to_specs(file, true, badge_index) } {
            add_badge_features(
                badge,
                GrfSpecFeatures::from_elements(&[GrfSpecFeature::GSF_INDUSTRYTILES]),
            );
        }
        add_badge_to_specs(
            shared,
            grffile.objectspec_size(),
            |id| grffile.objectspec_get(id),
            specs.object().badge_list,
            GrfSpecFeature::GSF_OBJECTS,
            badge,
            badge_index,
        );
        add_badge_to_specs(
            shared,
            grffile.airportspec_size(),
            |id| grffile.airportspec_get(id),
            specs.airport().badge_list,
            GrfSpecFeature::GSF_AIRPORTS,
            badge,
            badge_index,
        );
        add_badge_to_specs(
            shared,
            grffile.airtspec_size(),
            |id| grffile.airtspec_get(id),
            specs.airport_tile().badge_list,
            GrfSpecFeature::GSF_AIRPORTTILES,
            badge,
            badge_index,
        );
        add_badge_to_specs(
            shared,
            grffile.roadstops_size(),
            |id| grffile.roadstops_get(id),
            specs.road_stop().badge_list,
            GrfSpecFeature::GSF_ROADSTOPS,
            badge,
            badge_index,
        );
    }

    apply_badge_features_to_class_badges();
    (s.add_badge_classes_to_configuration)();
}

/// `AfterLoadGRFs`: finish loading `NewGRFs` and execute needed post-processing.
#[allow(
    unsafe_code,
    reason = "the loader's and engine loader's statics and the tables' finalisers (the module's contract)"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, AfterLoadGRFs (newgrf.cpp)"
)]
fn after_load_grfs(s: &Services) {
    let engine = s.engine();
    let shared = s.shared();

    // Cached callback groups are no longer needed.
    crate::newgrf_act2::reset_callbacks(true);

    crate::newgrf_stringmapping::finalise_string_mapping(shared);

    // Clear the action 6 override sprites.
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut *GRF_LINE_TO_ACTION6_SPRITE_OVERRIDE.get() }.clear();

    finalise_badges(s);

    // Polish cargoes
    crate::cargo_registry::finalise_cargo_array(s.cargo());

    // Pre-calculate all refit masks after loading GRF files.
    crate::engine_loading::calculate_refit_masks(engine);

    // Polish engines
    crate::engine_loading::finalise_engine_array(engine);

    // Set the actually used Canal properties
    crate::newgrf_canal::finalise_canals(s.shared());

    // Add all new houses to the house array.
    // SAFETY (each table borrow of this body): the module's contract.
    crate::house_definition::finalise(unsafe { &*s.houses });

    // Add all new industries to the industry array.
    unsafe { crate::industry::definitions::finalise() };

    // Add all new objects to the object array.
    finalise_objects_array(s);

    crate::cargo_registry::initialize_sorted_cargo_specs(s.cargo());

    // Sort the list of industry types.
    (s.sort_industries)();

    // Create dynamic list of industry legends for smallmap_gui.cpp
    (s.industry_legend)();

    // Build the routemap legend, based on the available cargos
    (s.linkstats_legend)();

    // Add all new airports to the airports array.
    unsafe {
        crate::airport_definitions::finalise_airports_array(&*s.airports);
        crate::airport_definitions::bind_airport_specs(s.airports);
    }

    // Update the townname generators list
    unsafe { crate::newgrf_townname::init_grf_town_generator_names() };

    // Run all queued vehicle list order changes
    crate::engine_loading::commit_vehicle_list_order_changes(engine);

    // Load old shore sprites in new position, if they were replaced by ActionA
    activate_old_shore(s);

    // Load old tram depot sprites in new position, if no new ones are present
    activate_old_tram_depot(s);

    // Set up custom rail types
    crate::type_registry::init_rail_types();
    crate::type_registry::init_road_types();

    for e in iterate_type(engine.capabilities, VehicleType::VEH_ROAD) {
        let g = crate::engine_loading::gted(index(engine.capabilities, e));
        // SAFETY (each `(*g)` of this loop): the engine loader's contract; each borrow ends
        // with its statement.
        if unsafe { (*g).rv_max_speed } != 0 {
            // Set RV maximum speed from the mph/0.8 unit value
            e.road_veh_info()
                .set_max_speed(u16::from(unsafe { (*g).rv_max_speed }) * 4);
        }

        let rtt = if e.info().misc_flags().test(EngineMiscFlag::RoadIsTram) {
            RoadTramType::RTT_TRAM
        } else {
            RoadTramType::RTT_ROAD
        };

        let file = e.get_grf(shared);
        let Some(file) = file.filter(|_| unsafe { (*g).roadtramtype } != 0) else {
            e.road_veh_info()
                .set_roadtype(if rtt == RoadTramType::RTT_TRAM {
                    RoadType::ROADTYPE_TRAM
                } else {
                    RoadType::ROADTYPE_ROAD
                });
            continue;
        };

        // Remove +1 offset.
        unsafe { (*g).roadtramtype -= 1 };

        let list = if rtt == RoadTramType::RTT_TRAM {
            file.tramtype_list()
        } else {
            file.roadtype_list()
        };
        let roadtramtype = usize::from(unsafe { (*g).roadtramtype });
        if roadtramtype < list.len() {
            // SAFETY: The index is below the list's length, and nothing has changed the list
            // since it was read.
            let rtl = unsafe { list.at(roadtramtype) };
            let rt = crate::type_registry::get_road_type_by_label(rtl, true);
            if rt != RoadType::INVALID_ROADTYPE
                && crate::road::availability::get_road_tram_type(rt) == rtt
            {
                e.road_veh_info().set_roadtype(rt);
                continue;
            }
        }

        // Road type is not available, so disable this engine
        e.info().set_climates(LandscapeTypes::EMPTY);
    }

    for e in iterate_type(engine.capabilities, VehicleType::VEH_TRAIN) {
        let g = crate::engine_loading::gted(index(engine.capabilities, e));
        let mut railtypes = RailTypes::EMPTY;
        let mut i = 0;
        // SAFETY: The engine loader's contract; each borrow ends with its statement.
        while let Some(&label) = unsafe { <[RailTypeLabel]>::get(&(*g).railtypelabels, i) } {
            let rt = crate::type_registry::get_rail_type_by_label(label, true);
            if rt != RailType::INVALID_RAILTYPE {
                railtypes = railtypes.set(rt, true);
            }
            i += 1;
        }

        if railtypes.any() {
            e.rail_veh_info().set_railtypes(railtypes);
            e.rail_veh_info().set_intended_railtypes(railtypes);
        } else {
            // Rail type is not available, so disable this engine
            e.info().set_climates(LandscapeTypes::EMPTY);
        }
    }

    crate::engine::set_year_engine_aging_stops(unsafe { &*s.engines });

    crate::newgrf::finalise_price_base_multipliers(s.shared());

    // Deallocate temporary loading data
    unsafe { &mut *crate::engine_loading::GTED.get() }.clear();
    unsafe { &mut *GRM_SPRITES.get() }.clear();
}

/// `LoadNewGRF`: load all the `NewGRFs`. `load_index` is the offset for the first sprite to
/// add, `num_baseset` the number of `NewGRFs` at the front of the list to look up in the
/// baseset dir instead of the newgrf dir.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` and the timers' statics (the module's contract)"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, LoadNewGRF (newgrf.cpp)"
)]
pub(crate) fn load_new_grf(s: &Services, load_index: SpriteID, num_baseset: u32) {
    use crate::timer_game_common as timer;
    let gps = cur_gps();

    // In case of networking we need to "sync" the start values
    // so all NewGRFs are loaded equally. For this we use the
    // start date of the game and we set the counters, etc. to
    // 0 so they're the same too.
    let date = timer::calendar_date();
    let year = timer::calendar_year();
    let date_fract = timer::calendar_date_fract();

    let economy_date = timer::economy_date();
    let economy_year = timer::economy_year();
    let economy_date_fract = timer::economy_date_fract();

    let tick_counter = (s.shared().tick_counter)();
    let display_opt = (s.display_opt)();

    if (s.finance.networking)() {
        timer::set_calendar_year(s.shared().settings().starting_year());
        timer::set_calendar_date(crate::timer_game_calendar::convert_ymd_to_date(
            timer::calendar_year(),
            0,
            1,
        ));
        timer::set_calendar_date_fract(0);

        timer::set_economy_year(EconomyYear::from_base(
            s.shared().settings().starting_year().base(),
        ));
        timer::set_economy_date(crate::timer_game_economy::convert_ymd_to_date(
            s.clocks,
            timer::economy_year(),
            0,
            1,
        ));
        timer::set_economy_date_fract(0);

        (s.set_tick_counter)(0);
        (s.set_display_opt)(0);
    }

    initialize_patch_flags(s);

    reset_new_grf_data(s);

    // Reset the status of all files, so we can 'retry' to load them.
    // This is needed when one for example rearranges the NewGRFs in-game
    // and a previously disabled NewGRF becomes usable. If it would not
    // be reset, the NewGRF would remain disabled even though it should
    // have been enabled.
    let configs = crate::newgrf_config::grfconfig();
    for i in 0..crate::newgrf_config::list_len(configs) {
        let c = crate::newgrf_config::list_at(configs, i);
        // SAFETY: The module's contract; each access ends with its statement.
        if unsafe { (*c).status } != GRFStatus::GCS_NOT_FOUND {
            // SAFETY: The module's contract; the access ends with its statement.
            unsafe { (*c).status = GRFStatus::GCS_UNKNOWN };
        }
    }

    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*gps).spriteid = load_index };

    // Load newgrf sprites
    // in each loading stage, (try to) open each file specified in the config
    // and load information from it.
    let mut stage = GrfLoadingStage::GLS_LABELSCAN;
    while stage <= GrfLoadingStage::GLS_ACTIVATION {
        // Set activated grfs back to will-be-activated between reservation- and
        // activation-stage. This ensures that action7/9 conditions 0x06 - 0x0A work correctly.
        for i in 0..crate::newgrf_config::list_len(configs) {
            let c = crate::newgrf_config::list_at(configs, i);
            // SAFETY: The module's contract; each access ends with its statement.
            if unsafe { (*c).status } == GRFStatus::GCS_ACTIVATED {
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*c).status = GRFStatus::GCS_INITIALISED };
            }
        }

        if stage == GrfLoadingStage::GLS_RESERVE {
            const DEFAULT_GRF_OVERRIDES: [(u32, u32); 3] = [
                // UKRS addons modifies UKRS
                (0x4444_2202_u32.swap_bytes(), 0x4444_0111_u32.swap_bytes()),
                // DBSetXL ECS extension modifies DBSetXL
                (0x6D62_0402_u32.swap_bytes(), 0x6D62_0401_u32.swap_bytes()),
                // LV4cut modifies LV4
                (0x4D65_6F20_u32.swap_bytes(), 0x4D65_6F17_u32.swap_bytes()),
            ];
            for grf_override in DEFAULT_GRF_OVERRIDES {
                crate::engine_loading::set_new_grf_override(grf_override.0, grf_override.1);
            }
        }

        let mut num_grfs = 0;
        let mut num_non_static = 0;

        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*gps).stage = stage };
        for i in 0..crate::newgrf_config::list_len(configs) {
            let c = crate::newgrf_config::list_at(configs, i);
            // SAFETY: The module's contract: the config is live, and no reference to it spans
            // a call; each access ends with its statement.
            if unsafe { (*c).status } == GRFStatus::GCS_DISABLED
                // SAFETY: The module's contract; the access ends with its statement.
                || unsafe { (*c).status } == GRFStatus::GCS_NOT_FOUND
            {
                continue;
            }
            if stage > GrfLoadingStage::GLS_INIT
                // SAFETY: The module's contract; the access ends with its statement.
                && unsafe { (*c).flags.test(GRFConfigFlag::InitOnly) }
            {
                continue;
            }

            let subdir = if num_grfs < num_baseset {
                Subdirectory::BASESET_DIR
            } else {
                Subdirectory::NEWGRF_DIR
            };
            // SAFETY: The module's contract; the access ends with its statement.
            if !s.exists(unsafe { filename_view(c).bytes() }, subdir) {
                debug!(
                    grf,
                    0,
                    "NewGRF file is missing '{}'; disabling",
                    // SAFETY: The module's contract; the access ends with its statement.
                    Bytes(unsafe { filename_view(c).bytes() })
                );
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*c).status = GRFStatus::GCS_NOT_FOUND };
                continue;
            }

            if stage == GrfLoadingStage::GLS_LABELSCAN {
                init_new_grf_file(c);
            }

            // SAFETY: The module's contract; the access ends with its statement.
            if !unsafe { (*c).flags.test(GRFConfigFlag::Static) }
                // SAFETY: The module's contract; the access ends with its statement.
                && !unsafe { (*c).flags.test(GRFConfigFlag::System) }
            {
                if num_non_static == crate::network_config::NETWORK_MAX_GRF_COUNT {
                    debug!(
                        grf,
                        0,
                        "'{}' is not loaded as the maximum number of non-static GRFs has been reached",
                        // SAFETY: The module's contract; the access ends with its statement.
                        Bytes(unsafe { filename_view(c).bytes() })
                    );
                    // SAFETY: The module's contract; the access ends with its statement.
                    unsafe { (*c).status = GRFStatus::GCS_DISABLED };
                    crate::newgrf_config::emplace_error(
                        c,
                        STR_NEWGRF_ERROR_MSG_FATAL,
                        0,
                        STR_NEWGRF_ERROR_TOO_MANY_NEWGRFS_LOADED,
                    );
                    continue;
                }
                num_non_static += 1;
            }

            num_grfs += 1;

            load_new_grf_file(s, c, stage, subdir, false);
            if stage == GrfLoadingStage::GLS_RESERVE {
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*c).flags.set(GRFConfigFlag::Reserved) };
            } else if stage == GrfLoadingStage::GLS_ACTIVATION {
                // SAFETY: The module's contract; the access ends with its statement.
                unsafe { (*c).flags.reset(GRFConfigFlag::Reserved) };
                native_assert!(
                    // SAFETY: The module's contract; the access ends with its statement.
                    crate::newgrf::get_file_by_grfid(unsafe { (*c).ident.grfid })
                        // SAFETY: The module's contract; the access ends with its statement.
                        == unsafe { (*gps).grffile }
                );
                // SAFETY: The module's contract; the access ends with its statement.
                clear_temporary_new_grf_data(unsafe { (*gps).grffile });
                crate::cargo_registry::build_cargo_translation_map(cur_grffile(s));
                debug!(
                    sprite,
                    2,
                    "LoadNewGRF: Currently {} sprites are loaded",
                    // SAFETY: The module's contract; the access ends with its statement.
                    unsafe { (*gps).spriteid }
                );
            } else if stage == GrfLoadingStage::GLS_INIT
                // SAFETY: The module's contract; the access ends with its statement.
                && unsafe { (*c).flags.test(GRFConfigFlag::InitOnly) }
            {
                // We're not going to activate this, so free whatever data we allocated
                // SAFETY: The module's contract; the access ends with its statement.
                clear_temporary_new_grf_data(unsafe { (*gps).grffile });
            }
        }
        stage.increment();
    }

    // We've finished reading files.
    // SAFETY: The module's contract; the access ends with its statement.
    unsafe {
        (*gps).grfconfig = ptr::null_mut();
        (*gps).grffile = ptr::null_mut();
    }

    // Pseudo sprite processing is finished; free temporary stuff
    GrfProcessingState::clear_data_for_next_file();

    // Call any functions that should be run after GRFs have been loaded.
    after_load_grfs(s);

    // Now revert back to the original situation
    timer::set_calendar_year(year);
    timer::set_calendar_date(date);
    timer::set_calendar_date_fract(date_fract);

    timer::set_economy_year(economy_year);
    timer::set_economy_date(economy_date);
    timer::set_economy_date_fract(economy_date_fract);

    (s.set_tick_counter)(tick_counter);
    (s.set_display_opt)(display_opt);
}

/// [`load_new_grf`] for C++'s `LoadNewGRF` facade.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_grf_load(s: &Services, load_index: SpriteID, num_baseset: u32) {
    load_new_grf(s, load_index, num_baseset);
}

/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    action2: std::ptr::null(),
    airport_classes: std::ptr::null(),
    airports: std::ptr::null(),
    cargo: std::ptr::null(),
    clocks: &crate::test_tables::CLOCK,
    engine: std::ptr::null(),
    engines: std::ptr::null(),
    finance: &crate::test_tables::FINANCE,
    generic: std::ptr::null(),
    global: std::ptr::null(),
    houses: std::ptr::null(),
    industry: std::ptr::null(),
    object_classes: std::ptr::null(),
    roadstop_classes: std::ptr::null(),
    station_classes: std::ptr::null(),
    stations: std::ptr::null(),
    text: std::ptr::null(),
    types: std::ptr::null(),

    dup_sprite: crate::test_tables::unreachable2,
    get_container_version: crate::test_tables::unreachable1,
    get_grf_sprite_offset: crate::test_tables::unreachable1,
    get_pos: crate::test_tables::unreachable1,
    load_next_sprite: crate::test_tables::unreachable3,
    read_block: crate::test_tables::unreachable3,
    read_byte: crate::test_tables::unreachable1,
    read_dword: crate::test_tables::unreachable1,
    read_grf_sprite_offsets: crate::test_tables::unreachable1,
    read_word: crate::test_tables::unreachable1,
    seek_to: crate::test_tables::unreachable3,
    set_unicode_glyph: crate::test_tables::unreachable3,
    skip_bytes: crate::test_tables::unreachable2,
    skip_sprite_data: crate::test_tables::unreachable3,

    calc_grf_md5sum: crate::test_tables::unreachable4,
    close_temporary: crate::test_tables::unreachable1,
    exists: crate::test_tables::unreachable3,
    game_loop_pause: crate::test_tables::unreachable0,
    open_cached: crate::test_tables::unreachable4,
    open_temporary: crate::test_tables::unreachable5,
    update_newgrf_scan_status: crate::test_tables::unreachable3,
    user_error: crate::test_tables::unreachable2,

    display_opt: crate::test_tables::unreachable0,
    set_display_opt: crate::test_tables::unreachable1,
    set_tick_counter: crate::test_tables::unreachable1,

    add_badge_classes_to_configuration: crate::test_tables::unreachable0,
    bind_objects_to_classes: crate::test_tables::unreachable0,
    clean_spritegroups: crate::test_tables::unreachable0,
    industry_legend: crate::test_tables::unreachable0,
    initialize_sounds: crate::test_tables::unreachable0,
    linkstats_legend: crate::test_tables::unreachable0,
    reset_bridges: crate::test_tables::unreachable0,
    reset_currencies: crate::test_tables::unreachable0,
    reset_faces: crate::test_tables::unreachable0,
    reset_objects: crate::test_tables::unreachable0,
    set_object_entity_spec: crate::test_tables::unreachable1,
    sort_industries: crate::test_tables::unreachable0,
};

#[cfg(test)]
mod param_set_tests {
    use super::param_set_operation;

    thread_local! {
        /// The native divisions `ParamSet` asked for: the slot, the dividend and the divisor.
        static DIVISIONS: std::cell::RefCell<Vec<(&'static str, i32, i32)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    /// What the recording slots return in place of the native trap.
    const QUOTIENT: i32 = 0x5EED;
    const REMAINDER: i32 = 0x5EE0;
    extern "C" fn divide(a: i32, b: i32) -> i32 {
        DIVISIONS.with_borrow_mut(|calls| calls.push(("divide", a, b)));
        QUOTIENT
    }
    extern "C" fn remainder(a: i32, b: i32) -> i32 {
        DIVISIONS.with_borrow_mut(|calls| calls.push(("remainder", a, b)));
        REMAINDER
    }
    const TABLE: crate::newgrf_spritegroup::Services =
        crate::newgrf_spritegroup::TEST_TABLE.with_divisions(divide, remainder);
    fn run(oper: u8, src1: u32, src2: u32) -> (Option<u32>, Vec<(&'static str, i32, i32)>) {
        DIVISIONS.with_borrow_mut(Vec::clear);
        let res = param_set_operation(|| &TABLE, oper, src1, src2);
        (res, DIVISIONS.with_borrow_mut(std::mem::take))
    }

    /// `ParamSet`'s signed division (0x0A) and modulo (0x0C) of `INT32_MIN` by `-1` overflow;
    /// the native division performs them and its result is stored. A zero divisor stores
    /// `src1` and divides nothing, and `INT32_MIN` by `1` divides in Rust.
    #[test]
    fn signed_division_of_int32_min_by_minus_one_divides_natively() {
        let min = i32::MIN.cast_unsigned();
        assert_eq!(
            run(0x0A, min, u32::MAX),
            (
                Some(QUOTIENT.cast_unsigned()),
                vec![("divide", i32::MIN, -1)]
            )
        );
        assert_eq!(
            run(0x0C, min, u32::MAX),
            (
                Some(REMAINDER.cast_unsigned()),
                vec![("remainder", i32::MIN, -1)]
            )
        );
        assert_eq!(run(0x0A, min, 0), (Some(min), vec![]));
        assert_eq!(run(0x0C, min, 0), (Some(min), vec![]));
        assert_eq!(run(0x0A, min, 1), (Some(min), vec![]));
        assert_eq!(run(0x0C, min, 1), (Some(0), vec![]));
    }
}
