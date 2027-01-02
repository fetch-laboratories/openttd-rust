/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Definitions of classes and constants related to houses from `house.h`, with the house
//! specifications and their storage.
//!
//! `_house_specs` and the empty spec of `HouseSpec::Get` are process-wide statics that C++
//! reads in place through the generated declaration. Every access holds the game-state mutex;
//! Rust takes a spec's pointer once per entry, reads its fields in place, and takes it again
//! after the vector can have grown or been reset. No reference into the storage survives a
//! callback.
use crate::cargo_type::{CargoLabel, CargoType, CargoTypes};
use crate::game_state::GameState;
use crate::gfx_type::Colours;
use crate::house_type::{HouseClassID, HouseID};
use crate::industrytype::{NativeVec, SubstituteProps};
use crate::landscape_type::LandscapeType;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_type::AnimationInfo;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::HouseCallbackMasks;
use crate::newgrf_specs::BadgeSpan;
use crate::services::Services;
use crate::services_assert::{native_assert, shared};
use crate::strings_type::StringID;
use crate::timer_game_calendar::CalendarYear;
use std::ptr::NonNull;

/// Simple value that indicates the house has reached the final stage of construction.
pub const TOWN_HOUSE_COMPLETED: u8 = 3;
/// No house class is assigned.
pub const HOUSE_NO_CLASS: HouseClassID = 0;
/// Offset for new houses.
pub const NEW_HOUSE_OFFSET: HouseID = 110;
/// Total number of houses.
pub const NUM_HOUSES: HouseID = 4096;
/// Invalid house ID sentinel.
pub const INVALID_HOUSE_ID: HouseID = u16::MAX;
/// Number of supported houses per `NewGRF`.
pub const NUM_HOUSES_PER_GRF: HouseID = NUM_HOUSES;
/// Max number of cargoes accepted by a tile.
pub const HOUSE_NUM_ACCEPTS: u8 = 16;
/// Original number of accepted cargo types.
pub const HOUSE_ORIGINAL_NUM_ACCEPTS: u8 = 3;

/// Get the `HouseZones` climate mask for the current landscape type; declared in `house.h`
/// (`GetClimateMaskForLandscape`), with the native unreachable landscape domain.
#[must_use]
pub fn get_climate_mask_for_landscape(landscape: LandscapeType) -> HouseZones {
    match landscape {
        LandscapeType::Temperate => HouseZones::from_element(HouseZone::ClimateTemperate),
        LandscapeType::Arctic => HouseZones::from_element(HouseZone::ClimateSubarcticAboveSnow)
            .with(HouseZones::from_element(
                HouseZone::ClimateSubarcticBelowSnow,
            )),
        LandscapeType::Tropic => HouseZones::from_element(HouseZone::ClimateSubtropic),
        LandscapeType::Toyland => HouseZones::from_element(HouseZone::ClimateToyland),
        _ => crate::services_assert::not_reached(),
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// `HouseSpec`.
    #[derive(Clone)]
    "HouseSpec" ["house_spec"] => pub struct HouseSpec {
        /* Standard properties */
        /// introduction year of the house
        pub min_year: CalendarYear => "TimerGameCalendar::Year",
        /// last year it can be built
        pub max_year: CalendarYear => "TimerGameCalendar::Year",
        /// population (Zero on other tiles in multi tile house.)
        pub population: u8,
        /// cost multiplier for removing it
        pub removal_cost: u8,
        /// building name
        pub building_name: StringID => "StringID",
        /// rating decrease if removed
        pub remove_rating_decrease: u16,
        /// mail generation multiplier (tile based, as the acceptances below)
        pub mail_generation: u8,
        /// acceptance level for the cargo slots
        pub cargo_acceptance: [u8; HOUSE_NUM_ACCEPTS as usize] => "uint8_t[HOUSE_NUM_ACCEPTS]",
        /// input cargo slots
        pub accepts_cargo: [CargoType; HOUSE_NUM_ACCEPTS as usize] => "CargoType[HOUSE_NUM_ACCEPTS]",
        /// some flags that describe the house (size, stadium etc...)
        pub building_flags: BuildingFlags => "BuildingFlags",
        /// where can it be built (climates, zones)
        pub building_availability: HouseZones => "HouseZones",
        /// the house is available to build (true by default, but can be disabled by newgrf)
        pub enabled: bool,
        /* NewHouses properties */
        /// Properties related the the grf file
        pub grf_prop: SubstituteProps => "SubstituteGRFFileProps",
        /// Bitmask of house callbacks that have to be called
        pub callback_mask: HouseCallbackMasks => "HouseCallbackMasks",
        /// 4 "random" colours
        pub random_colour: [Colours; 4] => "Colours[4]",
        /// Relative probability of appearing (16 is the standard value)
        pub probability: u8,
        /// some more flags
        pub extra_flags: HouseExtraFlags => "HouseExtraFlags",
        /// defines the class this house has (not grf file based)
        pub class_id: HouseClassID => "HouseClassID",
        /// information about the animation.
        pub animation: AnimationInfo => "AnimationInfo<void>",
        /// Periodic refresh multiplier
        pub processing_time: u8,
        /// The minimum number of years this house will survive before the town rebuilds it
        pub minimum_life: u8,
        /// Cargo types watched for acceptance.
        pub watched_cargoes: CargoTypes => "CargoTypes",
        /// The house's badges.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
        /// input landscape cargo slots
        pub accepts_cargo_label: [CargoLabel; HOUSE_ORIGINAL_NUM_ACCEPTS as usize] => "CargoLabel[HOUSE_ORIGINAL_NUM_ACCEPTS]",
    }
}

impl HouseSpec {
    /// `HouseSpec{}`: the members' defaults, `SubstituteGRFFileProps()` and
    /// `AnimationInfo<void>{}` included, and everything else zero.
    pub const EMPTY: Self = Self {
        min_year: CalendarYear::from_base(0),
        max_year: CalendarYear::from_base(0),
        population: 0,
        removal_cost: 0,
        building_name: StringID::from_base(0),
        remove_rating_decrease: 0,
        mail_generation: 0,
        cargo_acceptance: [0; HOUSE_NUM_ACCEPTS as usize],
        accepts_cargo: [CargoType::from_base(0); HOUSE_NUM_ACCEPTS as usize],
        building_flags: BuildingFlags::from_base(0),
        building_availability: HouseZones::from_base(0),
        enabled: false,
        grf_prop: SubstituteProps::new(0),
        callback_mask: HouseCallbackMasks::from_base(0),
        random_colour: [Colours::COLOUR_BEGIN; 4],
        probability: 0,
        extra_flags: HouseExtraFlags::from_base(0),
        class_id: 0,
        animation: AnimationInfo::DEFAULT,
        processing_time: 0,
        minimum_life: 0,
        watched_cargoes: CargoTypes::from_base(0),
        badges: NativeVec::new(),
        accepts_cargo_label: [CargoLabel::from_base(0); HOUSE_ORIGINAL_NUM_ACCEPTS as usize],
    };

    /// `HouseSpec::Get`: get the spec for a house ID. An ID at or past the vector's size gets
    /// the one empty house; this might happen if `NewGRF`s are changed.
    #[expect(
        unsafe_code,
        reason = "reads the specs vector's length and data in place"
    )]
    pub(crate) fn get(house_id: HouseID) -> *mut Self {
        native_assert!(house_id < NUM_HOUSES);
        // SAFETY: The module's contract: serialized storage, and no borrow outlives the read.
        let specs = unsafe { &*SPECS.get() };
        if usize::from(house_id) >= specs.len() {
            return EMPTY.get();
        }
        specs.as_mut_ptr().wrapping_add(usize::from(house_id))
    }

    /// `HouseSpec::Index`: `this - _house_specs.data()`, which the original also evaluates
    /// for a spec outside the vector; hence address arithmetic rather than `offset_from`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "static_cast<HouseID>(this - _house_specs.data()) of the pointer difference"
    )]
    #[expect(unsafe_code, reason = "reads the specs vector's data in place")]
    pub(crate) fn index(spec: *const Self) -> HouseID {
        // SAFETY: The module's contract: serialized storage, read once.
        let data = unsafe { (*SPECS.get()).as_mut_ptr() };
        ((spec as isize).wrapping_sub(data as isize) / std::mem::size_of::<Self>() as isize)
            as HouseID
    }

    /// `HouseSpec::operator=(HouseSpec &&)`: move `source` into `self`. The old badges of
    /// `self` are dropped and `source` keeps an empty badge vector and its other members.
    pub(crate) fn move_from(&mut self, source: &mut Self) {
        let badges = std::mem::take(&mut source.badges);
        *self = Self { badges, ..*source };
    }
}

/// The spec of a house, read in place. It is valid until the next change of the specs, which only
/// the loading of `NewGRF`s brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseSpecRef(NonNull<HouseSpec>);

impl HouseSpecRef {
    /// `HouseSpec::Get`.
    ///
    /// # Panics
    /// Never: a house past the specs has the empty one.
    #[must_use]
    pub fn get(house_id: HouseID) -> Self {
        Self(NonNull::new(HouseSpec::get(house_id)).expect("each house has a spec"))
    }

    /// `HouseSpec::Specs()`: the specs.
    #[expect(unsafe_code, reason = "names the specs of one view of the vector")]
    pub fn iterate() -> impl Iterator<Item = Self> {
        // SAFETY: The module's contract; the borrow ends with the statement.
        let specs = unsafe { house_specs() }.as_mut_ptr();
        (0..Self::count())
            .filter_map(move |index| NonNull::new(specs.wrapping_add(index)).map(Self))
    }

    /// `HouseSpec::Specs().size()`.
    #[expect(unsafe_code, reason = "reads the length of the specs")]
    #[must_use]
    pub fn count() -> usize {
        // SAFETY: The module's contract; the borrow ends with the statement.
        unsafe { house_specs() }.len()
    }

    /// The address of the spec.
    pub(crate) const fn as_ptr(self) -> *const HouseSpec {
        self.0.as_ptr()
    }

    crate::raw_field::record_accessors! {
        self => self.as_ptr();
        /// introduction year of the house
        @public get min_year: CalendarYear;
        /// last year it can be built
        @public get max_year: CalendarYear;
        /// population (Zero on other tiles in multi tile house.)
        @public get population: u8;
        /// building name
        @public get building_name: StringID;
        /// acceptance level for the cargo slots
        @public get cargo_acceptance: [u8; HOUSE_NUM_ACCEPTS as usize];
        /// cargo types accepted by this house
        @public get accepts_cargo: [CargoType; HOUSE_NUM_ACCEPTS as usize];
        /// some flags that describe the house (size, stadium etc...)
        @public get building_flags: BuildingFlags;
        /// where can it be built (climates, zones)
        @public get building_availability: HouseZones;
        /// the house is available to build (true by default, but can be disabled by newgrf)
        @public get enabled: bool;
        /// Bitmask of house callbacks that have to be called
        @public get callback_mask: HouseCallbackMasks;
        /// some more flags
        @public get extra_flags: HouseExtraFlags;
    }
    crate::raw_field::record_accessors! {
        self => self.as_ptr(), grf_prop.props;
        /// The number of the house in its file.
        @public get local_id: u16;
        /// The ID of its file, or 0.
        @public get grfid: u32;
    }

    /// `spec->Index()`: the index of this spec.
    #[must_use]
    pub fn index(self) -> HouseID {
        HouseSpec::index(self.as_ptr())
    }

    /// `spec->badges`.
    #[expect(unsafe_code, reason = "reads the header of the live badge vector")]
    #[must_use]
    pub fn badges(self) -> BadgeSpan {
        // SAFETY: The module's contract; the header is read, not the IDs.
        let (data, len) = unsafe { NativeVec::raw_parts(&raw const (*self.as_ptr()).badges) };
        BadgeSpan {
            data: data.cast(),
            len,
        }
    }

    /// `spec->grf_prop.HasGrfFile()`: test if this house was introduced by a `NewGRF`.
    #[expect(unsafe_code, reason = "borrows the live props for a field-sized load")]
    #[must_use]
    pub fn has_grf_file(self) -> bool {
        // SAFETY: The module's contract: nothing writes a spec during the call.
        unsafe { (*self.as_ptr()).grf_prop.has_grf_file() }
    }

    /// `spec->grf_prop.grffile`, of a house that a `NewGRF` introduced.
    #[must_use]
    pub fn grf_file(self) -> GRFFileRef<'static> {
        spec_grffile(shared(), self.as_ptr())
    }
}

/// The handle of `hs->grf_prop.grffile`, a file the original dereferences when the house's callback
/// has answered.
#[expect(unsafe_code, reason = "a field-sized load of the house's spec")]
pub(crate) fn spec_grffile(s: &Services, hs: *const HouseSpec) -> GRFFileRef<'_> {
    // SAFETY: The module's contract: `hs` is live; one field-sized load. A spec's file is live until
    // the loader's next reset, and a house whose callback answered has one.
    unsafe { GRFFileRef::of(s, (*hs).grf_prop.props.grffile.cast()) }
}

/// `_house_specs`.
static SPECS: GameState<NativeVec<HouseSpec>> = GameState::new(NativeVec::new());
/// The `static HouseSpec empty` of `HouseSpec::Get`.
static EMPTY: GameState<HouseSpec> = GameState::new(HouseSpec::EMPTY);

/// `_house_specs`, the vector itself, for its edits.
///
/// # Safety
/// The game-state mutex is held, and the borrow ends before any call that can reach the
/// vector again.
#[expect(unsafe_code, reason = "borrows the process-wide specs vector")]
pub(crate) unsafe fn house_specs<'a>() -> &'a mut NativeVec<HouseSpec> {
    // SAFETY: The caller's contract.
    unsafe { &mut *SPECS.get() }
}

/// `_house_specs`, for C++'s inline accessors (`house.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_specs() -> *mut NativeVec<HouseSpec> {
    SPECS.get()
}

/// The empty spec of `HouseSpec::Get`, for C++'s inline accessors (`house.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_spec_empty() -> *mut HouseSpec {
    EMPTY.get()
}

/// Native `BuildingFlag` bit positions, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BuildingFlag(u8);

impl BuildingFlag {
    /// Native `Size1x1`.
    pub const Size1x1: Self = Self(0);
    /// Native `NotSloped`.
    pub const NotSloped: Self = Self(1);
    /// Native `Size2x1`.
    pub const Size2x1: Self = Self(2);
    /// Native `Size1x2`.
    pub const Size1x2: Self = Self(3);
    /// Native `Size2x2`.
    pub const Size2x2: Self = Self(4);
    /// Native `IsAnimated`.
    pub const IsAnimated: Self = Self(5);
    /// Native `IsChurch`.
    pub const IsChurch: Self = Self(6);
    /// Native `IsStadium`.
    pub const IsStadium: Self = Self(7);
}

/// Native `BuildingFlags`, retaining all size and property bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BuildingFlags(u8);
crate::strong_typedef_type::impl_base!(BuildingFlags, u8);

impl BuildingFlags {
    /// Native footprint masks, including all north-tile sizes.
    pub const BUILDING_HAS_1_TILE: Self =
        Self::from_element(BuildingFlag::Size1x1).with(Self::BUILDING_HAS_2_TILES);
    /// All multitile north-tile sizes.
    pub const BUILDING_HAS_2_TILES: Self = Self::from_element(BuildingFlag::Size2x1)
        .with(Self::from_element(BuildingFlag::Size1x2))
        .with(Self::BUILDING_HAS_4_TILES);
    /// North tile of a four-tile house.
    pub const BUILDING_HAS_4_TILES: Self = Self::from_element(BuildingFlag::Size2x2);
    /// Footprints extending along X.
    pub const BUILDING_2_TILES_X: Self =
        Self::from_element(BuildingFlag::Size2x1).with(Self::BUILDING_HAS_4_TILES);
    /// Footprints extending along Y.
    pub const BUILDING_2_TILES_Y: Self =
        Self::from_element(BuildingFlag::Size1x2).with(Self::BUILDING_HAS_4_TILES);
}

crate::base_bitset_type::impl_enum_bitset!(
    BuildingFlags, BuildingFlag, u8;
    from_element, with, without, any, test;
    bitset_ops
);

/// Native `HouseZone` bit positions, retaining the full byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HouseZone(u8);
crate::enum_type::impl_underlying!(HouseZone, u8; to_underlying, #[cfg(test)] from_underlying);

impl HouseZone {
    /// Town edge.
    pub const TownEdge: Self = Self(0);
    /// Town outskirts.
    pub const TownOutskirt: Self = Self(1);
    /// Outer suburbs.
    pub const TownOuterSuburb: Self = Self(2);
    /// Inner suburbs.
    pub const TownInnerSuburb: Self = Self(3);
    /// Town centre.
    pub const TownCentre: Self = Self(4);
    /// End of town zones.
    pub const TownEnd: Self = Self(5);
    /// Building can appear in sub-arctic climate above the snow line.
    pub const ClimateSubarcticAboveSnow: Self = Self(11);
    /// Building can appear in temperate climate.
    pub const ClimateTemperate: Self = Self(12);
    /// Building can appear in sub-arctic climate below the snow line.
    pub const ClimateSubarcticBelowSnow: Self = Self(13);
    /// Building can appear in subtropical climate.
    pub const ClimateSubtropic: Self = Self(14);
    /// Building can appear in toyland climate.
    pub const ClimateToyland: Self = Self(15);
}

/// Native `HouseZones`, retaining every underlying availability bit.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HouseZones(u16);
crate::strong_typedef_type::impl_base!(HouseZones, u16);

impl HouseZones {
    /// All town zones.
    pub const HZ_ZONE_ALL: Self = Self::from_element(HouseZone::TownEdge)
        .with(Self::from_element(HouseZone::TownOutskirt))
        .with(Self::from_element(HouseZone::TownOuterSuburb))
        .with(Self::from_element(HouseZone::TownInnerSuburb))
        .with(Self::from_element(HouseZone::TownCentre));
    /// All climates, including both sides of the sub-arctic snow line.
    pub const HZ_CLIMATE_ALL: Self = Self::from_element(HouseZone::ClimateSubarcticAboveSnow)
        .with(Self::from_element(HouseZone::ClimateTemperate))
        .with(Self::from_element(HouseZone::ClimateSubarcticBelowSnow))
        .with(Self::from_element(HouseZone::ClimateSubtropic))
        .with(Self::from_element(HouseZone::ClimateToyland));

    /// Native set iteration, visiting set elements in ascending bit order. Like the
    /// native `SetBitIterator`, it visits only the set bits.
    pub fn iter(self) -> impl Iterator<Item = HouseZone> {
        use crate::bitmath_func::{find_first_bit, kill_first_bit_u32};
        let mut bits = u32::from(self.0);
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let zone = HouseZone(find_first_bit(u64::from(bits)));
            bits = kill_first_bit_u32(bits);
            Some(zone)
        })
    }
}
crate::base_bitset_type::impl_enum_bitset!(
    HouseZones, HouseZone, u16;
    from_element, with, any, all, test;
    bitset_ops
);

/// Number of town zones in `house.h`.
pub const NUM_HOUSE_ZONES: u32 = HouseZone::TownEnd.0 as u32;

/// Native `HouseExtraFlag` bit positions, retaining the full byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HouseExtraFlag(u8);

impl HouseExtraFlag {
    /// This house only appears during town generation in random games, hence historical.
    pub const BuildingIsHistorical: Self = Self(0);
    /// Towns and AI will not remove this house, while human players can.
    pub const BuildingIsProtected: Self = Self(1);
    /// Synchronized callback 1B is performed on multitile houses.
    pub const SynchronisedCallback1B: Self = Self(2);
    /// Callback 1A needs random bits.
    pub const Callback1ARandomBits: Self = Self(3);
}

/// Native `HouseExtraFlags`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HouseExtraFlags(u8);
crate::strong_typedef_type::impl_base!(HouseExtraFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(HouseExtraFlags, HouseExtraFlag, u8; from_element, test);

/// `GetTranslatedHouseID`: do `HouseID` translation (substitution) for `NewGRF` houses. Returns the
/// house's override ID where it has one, otherwise the house ID itself.
#[expect(unsafe_code, reason = "one field-sized load of a spec")]
pub(crate) fn get_translated_house_id(hid: HouseID) -> HouseID {
    let hs = HouseSpec::get(hid);
    // SAFETY: The module's contract; one field-sized load.
    let override_id = unsafe { (*hs).grf_prop.override_id };
    if override_id == INVALID_HOUSE_ID {
        hid
    } else {
        override_id
    }
}

/// The test fixture of the specs: a test that reads or changes `_house_specs` or the empty
/// spec installs its specs through [`fixture::Specs`], which restores both when dropped.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{EMPTY, HouseSpec, NativeVec, SPECS};

    /// The installed specs; the statics' previous contents come back on drop.
    pub(crate) struct Specs {
        saved: Option<(NativeVec<HouseSpec>, HouseSpec)>,
    }
    #[expect(
        unsafe_code,
        reason = "swaps the process-wide statics in a process with one test"
    )]
    impl Specs {
        /// Install `specs` as `_house_specs`, with `HouseSpec{}` as the empty spec.
        pub(crate) fn install(specs: Vec<HouseSpec>) -> Self {
            // SAFETY: The process's one test alone reaches the statics.
            let saved = unsafe {
                (
                    std::mem::replace(&mut *SPECS.get(), NativeVec::from_vec(specs)),
                    std::mem::replace(&mut *EMPTY.get(), HouseSpec::EMPTY),
                )
            };
            Self { saved: Some(saved) }
        }
    }
    #[expect(
        unsafe_code,
        reason = "restores the process-wide statics in a process with one test"
    )]
    impl Drop for Specs {
        fn drop(&mut self) {
            if let Some((specs, empty)) = self.saved.take() {
                // SAFETY: As in `install`.
                unsafe {
                    *SPECS.get() = specs;
                    *EMPTY.get() = empty;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HouseZone, HouseZones};

    /// `GetClimateMaskForLandscape`'s default case is `NOT_REACHED()`: a landscape past
    /// `LT_TOYLAND` reaches the shared table's native unreachable binding.
    #[test]
    fn climate_mask_of_an_unknown_landscape_takes_the_native_unreachable_path() {
        crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
        let _ = super::get_climate_mask_for_landscape(
            crate::landscape_type::LandscapeType::from_underlying(4),
        );
    }

    /// `HouseSpec::Get` gives an ID at the vector's size and `NUM_HOUSES - 1` the same
    /// address, the one empty spec's, whose members are the original's `HouseSpec{}` defaults:
    /// `SubstituteGRFFileProps()` with both IDs 0, `AnimationInfo<void>{}` with status
    /// `NoAnimation` and speed 2, and every other member zero.
    #[test]
    #[expect(unsafe_code, reason = "reads the empty spec the fixture installed")]
    fn get_past_the_vector_returns_the_empty_spec() {
        let _specs = super::fixture::Specs::install(vec![super::HouseSpec::EMPTY; 3]);
        let past = super::HouseSpec::get(3);
        assert_eq!(past, super::HouseSpec::get(super::NUM_HOUSES - 1));
        assert_ne!(past, super::HouseSpec::get(2));
        assert_eq!(super::HouseSpec::index(super::HouseSpec::get(2)), 2);
        // SAFETY: The installed empty spec, which nothing else reaches under the fixture.
        let empty = unsafe { &*past };
        assert_eq!(empty.min_year.base(), 0);
        assert_eq!(empty.max_year.base(), 0);
        assert_eq!((empty.population, empty.removal_cost), (0, 0));
        assert_eq!(empty.building_name.base(), 0);
        assert_eq!(
            (empty.remove_rating_decrease, empty.mail_generation),
            (0, 0)
        );
        assert_eq!(empty.cargo_acceptance, [0; 16]);
        assert!(empty.accepts_cargo.iter().all(|cargo| cargo.base() == 0));
        assert_eq!(empty.building_flags.base(), 0);
        assert_eq!(empty.building_availability.base(), 0);
        assert!(!empty.enabled);
        assert_eq!(
            (
                empty.grf_prop.local_id,
                empty.grf_prop.grfid,
                empty.grf_prop.subst_id,
                empty.grf_prop.override_id
            ),
            (0, 0, 0, 0)
        );
        assert!(empty.grf_prop.grffile.is_null());
        assert!(
            empty
                .grf_prop
                .spritegroups
                .iter()
                .all(|group| group.is_null())
        );
        assert_eq!(empty.callback_mask.base(), 0);
        assert!(
            empty
                .random_colour
                .iter()
                .all(|colour| colour.to_underlying() == 0)
        );
        assert_eq!(empty.probability, 0);
        assert_eq!(empty.extra_flags.base(), 0);
        assert_eq!(empty.class_id, 0);
        assert_eq!(
            (
                empty.animation.frames,
                empty.animation.status.to_underlying(),
                empty.animation.speed
            ),
            (0, 0xFF, 2)
        );
        assert_eq!((empty.processing_time, empty.minimum_life), (0, 0));
        assert_eq!(empty.watched_cargoes.base(), 0);
        assert!(empty.badges.is_empty());
        assert!(
            empty
                .accepts_cargo_label
                .iter()
                .all(|label| label.base() == 0)
        );
    }

    #[test]
    fn house_zones_iter_visits_set_bits_in_ascending_order() {
        for mask in 0..=u16::MAX {
            let zones = HouseZones::from_base(mask);
            let expected: Vec<HouseZone> = (0..16_u8)
                .map(HouseZone::from_underlying)
                .filter(|&zone| zones.test(zone))
                .collect();
            assert_eq!(
                zones.iter().collect::<Vec<_>>(),
                expected,
                "mask {mask:#06x}"
            );
        }
    }
}
