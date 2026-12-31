/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `cargotype.h`: the cargo vocabulary, `CargoSpec`, and the storage of `CargoSpec::array` and
//! of the lists over it.
//!
//! The specs and the lists are process-wide statics, which C++ reads in place through references
//! bound at startup. The kept consoles also write specs. `NewGRF` loading and language loading
//! change them, outside the game loop and command execution. A link graph worker reads one spec's
//! `classes` while its job runs, as the original's does. [`CargoSpecRef`] therefore reaches each
//! member by one field-sized raw load or store, and no reference to a spec or a list is live
//! across a call that can reach either.
use crate::cargo_registry::{get_custom_cargo_sprite, iterate_sorted_cargo_specs};
use crate::cargo_type::{CargoArray, CargoLabel, CargoType};
use crate::game_state::GameState;
use crate::geometry_func::maxdim;
use crate::geometry_type::Dimension;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::get_sprite_size;
use crate::gfx_type::{PixelColour, SpriteID};
use crate::industrytype::{NativeSpan, NativeVec};
use crate::newgrf::GRFFile;
use crate::newgrf_callbacks::CargoCallbackMasks;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::sprites::SPR_CARGO_GOODS;
use crate::strings::append_list_separator;
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::{Integer, String};
use crate::table::strings::STR_LAND_AREA_INFORMATION_CARGO_EIGHTS;

/// Constant representing invalid cargo.
pub const INVALID_CARGO_BITNUM: u8 = 0xFF;

/// `lengthof(CargoSpec::array)`.
const ARRAY_SIZE: usize = CargoType::NUM_CARGO.base() as usize;
/// `NUM_TPE`, as the bound of a C array.
const NUM_TPE: usize = TownProductionEffect::NUM_TPE.to_underlying() as usize;

crate::abi::shared_records! {
    fn abi_record;
    /// `CargoSpec`: specification of a cargo type. C++ derives its `CargoSpec` from the generated
    /// declaration and adds the original's member functions, but no data.
    #[derive(Clone, Copy)]
    "OpenTTDCargoSpec" ["cargo_spec"] => pub struct CargoSpec {
        /// Unique label of the cargo type.
        pub label: CargoLabel => "CargoLabel",
        /// Cargo bit number, is `INVALID_CARGO_BITNUM` for a non-used spec.
        pub bitnum: u8,
        /// Colour of the cargo in graphs and link graph overlays.
        pub legend_colour: u8 => "PixelColour",
        /// Colour of the station rating bars.
        pub rating_colour: u8 => "PixelColour",
        /// Weight of a single unit of this cargo type in 1/16 ton (62.5 kg).
        pub weight: u8,
        /// Capacity multiplier for vehicles. (8 fractional bits)
        pub multiplier: u16,
        /// Classes of this cargo type.
        pub classes: CargoClasses => "CargoClasses",
        /// Initial payment rate before inflation is applied.
        pub initial_payment: i32,
        /// Transit times beyond which the payment falls, then falls faster.
        pub transit_periods: [u8; 2] => "uint8_t[2]",
        /// Cargo type is considered to be freight (affects train freight multiplier).
        pub is_freight: bool,
        /// The effect that delivering this cargo type has on towns. Also affects destination of
        /// subsidies.
        pub town_acceptance_effect: TownAcceptanceEffect => "TownAcceptanceEffect",
        /// The effect on town cargo production.
        pub town_production_effect: TownProductionEffect => "TownProductionEffect",
        /// Town production multiplier, if commanded by `TownProductionEffect`.
        pub town_production_multiplier: u16,
        /// Bitmask of cargo callbacks that have to be called
        pub callback_mask: CargoCallbackMasks => "CargoCallbackMasks",
        /// Name of this type of cargo.
        pub name: StringID => "StringID",
        /// Name of a single entity of this type of cargo.
        pub name_single: StringID => "StringID",
        /// Name of a single unit of cargo of this type.
        pub units_volume: StringID => "StringID",
        /// Text for multiple units of cargo of this type.
        pub quantifier: StringID => "StringID",
        /// Two letter abbreviation for this cargo type.
        pub abbrev: StringID => "StringID",
        /// Icon to display this cargo type, may be `0xFFF` (which means to resolve an action123
        /// chain).
        pub sprite: SpriteID,
        /// `NewGRF` where `group` belongs to.
        pub grffile: *const GRFFile => "const GRFFile *",
        /// The sprite group of the cargo's icon and callbacks.
        pub group: *const SpriteGroup => "const SpriteGroup *",
        /// Payment rate after inflation is applied.
        pub current_payment: i64 => "Money",
    }
    /// The lists of `cargotype.cpp` over the specs, which C++ reads in place under their names.
    "OpenTTDCargoSpecLists" ["cargo_spec"] => pub struct CargoSpecLists {
        /// `_sorted_cargo_specs`: cargo specifications sorted alphabetically by name.
        pub sorted_cargo_specs: NativeVec<*const CargoSpec> => "RustVector<const CargoSpec *>",
        /// `_sorted_standard_cargo_specs`: standard cargo specifications sorted alphabetically by
        /// name: the first elements of `sorted_cargo_specs`.
        pub sorted_standard_cargo_specs: NativeSpan<*const CargoSpec> => "std::span<const CargoSpec *>",
        /// `CargoSpec::town_production_cargoes`: list of cargo specs for each Town Product Effect.
        pub town_production_cargoes: [NativeVec<*const CargoSpec>; NUM_TPE] => "RustVector<const CargoSpec *>[NUM_TPE]",
    }
}

impl CargoSpec {
    /// `CargoSpec{}`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "uint16_t town_production_multiplier = TOWN_PRODUCTION_DIVISOR"
    )]
    pub const DEFAULT: Self = Self {
        label: CargoLabel::from_base(0),
        bitnum: INVALID_CARGO_BITNUM,
        legend_colour: 0,
        rating_colour: 0,
        weight: 0,
        multiplier: 0x100,
        classes: CargoClasses::EMPTY,
        initial_payment: 0,
        transit_periods: [0; 2],
        is_freight: false,
        town_acceptance_effect: TownAcceptanceEffect::TAE_NONE,
        town_production_effect: TownProductionEffect::INVALID_TPE,
        town_production_multiplier: TOWN_PRODUCTION_DIVISOR as u16,
        callback_mask: CargoCallbackMasks::from_base(0),
        name: StringID::from_base(0),
        name_single: StringID::from_base(0),
        units_volume: StringID::from_base(0),
        quantifier: StringID::from_base(0),
        abbrev: StringID::from_base(0),
        sprite: 0,
        grffile: std::ptr::null(),
        group: std::ptr::null(),
        current_payment: 0,
    };
}

/// `CargoSpec::array`: array holding all `CargoSpec`s. Language loading sorts the default specs
/// before the first climate setup.
static ARRAY: GameState<[CargoSpec; ARRAY_SIZE]> = GameState::new([CargoSpec::DEFAULT; ARRAY_SIZE]);

static LISTS: GameState<CargoSpecLists> = GameState::new(CargoSpecLists {
    sorted_cargo_specs: NativeVec::new(),
    sorted_standard_cargo_specs: NativeSpan::EMPTY,
    town_production_cargoes: [const { NativeVec::new() }; NUM_TPE],
});

/// `CargoSpec::array`, to which C++ binds a reference; stable for the process.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_specs() -> *mut CargoSpec {
    ARRAY.get().cast()
}

/// The lists over the specs, stable for the process.
pub(crate) fn lists() -> *mut CargoSpecLists {
    LISTS.get()
}

/// [`lists`], to which C++ binds references.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_spec_lists() -> *mut CargoSpecLists {
    lists()
}

/// A `CargoSpec *`: an element of `CargoSpec::array`, which lives for the process, so that a
/// handle may be kept across any call. What a member holds is read again at each call.
#[derive(Clone, Copy, Debug)]
pub struct CargoSpecRef(*mut CargoSpec);

/// `CargoSpec::Get`: retrieve cargo details for the given cargo type.
#[must_use]
pub fn cargo_spec_get(index: CargoType) -> CargoSpecRef {
    native_assert!(usize::from(index.base()) < ARRAY_SIZE);
    CargoSpecRef(
        ARRAY
            .get()
            .cast::<CargoSpec>()
            .wrapping_add(usize::from(index.base())),
    )
}

/// `CargoSpec::Iterate`: each valid spec in cargo order. Each slot is looked up and tested
/// with `IsValid` as the iteration advances, as `Iterator::ValidateIndex` does.
pub(crate) fn iterate() -> impl Iterator<Item = CargoSpecRef> {
    (0..CargoType::NUM_CARGO.base())
        .map(|index| cargo_spec_get(CargoType::from_base(index)))
        .filter(|cs| cs.is_valid())
}

impl CargoSpecRef {
    /// The handle of a spec C++ passes or a list holds, which is an element of
    /// `CargoSpec::array`.
    pub(crate) fn of(cs: *const CargoSpec) -> Self {
        Self(cs.cast_mut())
    }

    /// The record itself, for a list or a service that takes the spec.
    pub(crate) fn as_ptr(self) -> *const CargoSpec {
        self.0
    }

    /// `CargoSpec::Index`: determines index of this cargospec (in the `CargoSpec::array` array).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "CargoSpec::Index's conversion of this - CargoSpec::array to CargoType"
    )]
    #[must_use]
    pub fn index(self) -> CargoType {
        let offset = self.0.addr().wrapping_sub(ARRAY.get().addr());
        CargoType::from_base((offset / size_of::<CargoSpec>()) as u8)
    }

    /// `CargoSpec::IsValid`: tests for validity of this cargospec.
    /// `assert(cs->IsValid())` can be triggered when GRF config is modified.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.bitnum() != INVALID_CARGO_BITNUM
    }

    /// `CargoSpec::WeightOfNUnits`.
    #[must_use]
    pub fn weight_of_n_units(self, n: u32) -> u64 {
        u64::from(n.wrapping_mul(u32::from(self.weight())) / 16)
    }

    /// `CargoSpec::WeightOfNUnitsInTrain`.
    #[must_use]
    pub fn weight_of_n_units_in_train(self, n: u32) -> u64 {
        let n = if self.is_freight() {
            n.wrapping_mul(u32::from(settings_game().vehicle.freight_trains.get()))
        } else {
            n
        };
        self.weight_of_n_units(n)
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
impl CargoSpecRef {
    /// The record's value.
    #[cfg(test)]
    pub(crate) fn load(self) -> CargoSpec {
        // SAFETY: As for `assign`.
        unsafe { self.0.read() }
    }

    /// `*this = cs`.
    pub(crate) fn assign(self, cs: CargoSpec) {
        // SAFETY: The handle names an element of the static, to which no reference is live (the
        // module contract).
        unsafe { self.0.write(cs) }
    }

    /// `CargoSpec::label`: unique label of the cargo type.
    pub(crate) fn label(self) -> CargoLabel {
        read_field!(self.0, label)
    }

    /// `CargoSpec::bitnum`: cargo bit number, is `INVALID_CARGO_BITNUM` for a non-used spec.
    pub(crate) fn bitnum(self) -> u8 {
        read_field!(self.0, bitnum)
    }

    /// `CargoSpec::weight`: weight of a single unit of this cargo type in 1/16 ton (62.5 kg).
    pub(crate) fn weight(self) -> u8 {
        read_field!(self.0, weight)
    }

    /// `CargoSpec::multiplier`: capacity multiplier for vehicles. (8 fractional bits)
    pub(crate) fn multiplier(self) -> u16 {
        read_field!(self.0, multiplier)
    }

    /// `CargoSpec::classes`: classes of this cargo type.
    pub(crate) fn classes(self) -> CargoClasses {
        read_field!(self.0, classes)
    }

    /// `CargoSpec::initial_payment`: initial payment rate before inflation is applied.
    pub(crate) fn initial_payment(self) -> i32 {
        read_field!(self.0, initial_payment)
    }

    /// `CargoSpec::transit_periods`.
    pub(crate) fn transit_periods(self) -> [u8; 2] {
        read_field!(self.0, transit_periods)
    }

    /// `CargoSpec::is_freight`: cargo type is considered to be freight.
    pub(crate) fn is_freight(self) -> bool {
        read_field!(self.0, is_freight)
    }

    /// `CargoSpec::town_acceptance_effect`: the effect that delivering this cargo type has
    /// on towns. Also affects destination of subsidies.
    pub(crate) fn town_acceptance_effect(self) -> TownAcceptanceEffect {
        read_field!(self.0, town_acceptance_effect)
    }

    /// `CargoSpec::town_production_effect`: the effect on town cargo production.
    pub(crate) fn town_production_effect(self) -> TownProductionEffect {
        read_field!(self.0, town_production_effect)
    }

    /// `CargoSpec::town_production_multiplier`: town production multiplier, if commanded by
    /// `TownProductionEffect`.
    pub(crate) fn town_production_multiplier(self) -> u16 {
        read_field!(self.0, town_production_multiplier)
    }

    /// `CargoSpec::callback_mask`: bitmask of cargo callbacks that have to be called.
    pub(crate) fn callback_mask(self) -> CargoCallbackMasks {
        read_field!(self.0, callback_mask)
    }

    /// `CargoSpec::name`: name of this type of cargo.
    #[must_use]
    pub fn name(self) -> StringID {
        read_field!(self.0, name)
    }

    /// `CargoSpec::units_volume`: name of a single unit of cargo of this type.
    pub(crate) fn units_volume(self) -> StringID {
        read_field!(self.0, units_volume)
    }

    /// `CargoSpec::quantifier`: text for multiple units of cargo of this type.
    pub(crate) fn quantifier(self) -> StringID {
        read_field!(self.0, quantifier)
    }

    /// `CargoSpec::grffile`: `NewGRF` where `group` belongs to.
    pub(crate) fn grffile(self) -> *const GRFFile {
        read_field!(self.0, grffile)
    }

    /// `CargoSpec::group`.
    pub(crate) fn group(self) -> *const SpriteGroup {
        read_field!(self.0, group)
    }

    /// `CargoSpec::current_payment`.
    pub(crate) fn current_payment(self) -> i64 {
        read_field!(self.0, current_payment)
    }

    /// `CargoSpec::rating_colour`.
    #[must_use]
    pub fn rating_colour(self) -> PixelColour {
        PixelColour {
            p: read_field!(self.0, rating_colour),
        }
    }

    /// `CargoSpec::abbrev`: two letter abbreviation for this cargo type.
    #[must_use]
    pub fn abbrev(self) -> StringID {
        read_field!(self.0, abbrev)
    }

    /// `CargoSpec::legend_colour`.
    #[must_use]
    pub fn legend_colour(self) -> PixelColour {
        PixelColour {
            p: read_field!(self.0, legend_colour),
        }
    }

    /// Store `CargoSpec::label`.
    pub(crate) fn set_label(self, label: CargoLabel) {
        write_field!(self.0, label, label);
    }

    /// Store `CargoSpec::bitnum`.
    pub(crate) fn set_bitnum(self, bitnum: u8) {
        write_field!(self.0, bitnum, bitnum);
    }

    /// Store `CargoSpec::legend_colour`.
    pub(crate) fn set_legend_colour(self, legend_colour: u8) {
        write_field!(self.0, legend_colour, legend_colour);
    }

    /// Store `CargoSpec::rating_colour`.
    pub(crate) fn set_rating_colour(self, rating_colour: u8) {
        write_field!(self.0, rating_colour, rating_colour);
    }

    /// Store `CargoSpec::weight`.
    pub(crate) fn set_weight(self, weight: u8) {
        write_field!(self.0, weight, weight);
    }

    /// Store `CargoSpec::multiplier`.
    pub(crate) fn set_multiplier(self, multiplier: u16) {
        write_field!(self.0, multiplier, multiplier);
    }

    /// Store `CargoSpec::classes`.
    pub(crate) fn set_classes(self, classes: CargoClasses) {
        write_field!(self.0, classes, classes);
    }

    /// Store `CargoSpec::initial_payment`.
    pub(crate) fn set_initial_payment(self, initial_payment: i32) {
        write_field!(self.0, initial_payment, initial_payment);
    }

    /// Store `CargoSpec::transit_periods[index]`.
    pub(crate) fn set_transit_periods(self, index: usize, transit_periods: u8) {
        write_field!(self.0, transit_periods[index], transit_periods);
    }

    /// Store `CargoSpec::is_freight`.
    pub(crate) fn set_is_freight(self, is_freight: bool) {
        write_field!(self.0, is_freight, is_freight);
    }

    /// Store `CargoSpec::town_acceptance_effect`.
    pub(crate) fn set_town_acceptance_effect(self, town_acceptance_effect: TownAcceptanceEffect) {
        write_field!(self.0, town_acceptance_effect, town_acceptance_effect);
    }

    /// Store `CargoSpec::town_production_effect`.
    pub(crate) fn set_town_production_effect(self, town_production_effect: TownProductionEffect) {
        write_field!(self.0, town_production_effect, town_production_effect);
    }

    /// Store `CargoSpec::town_production_multiplier`.
    pub(crate) fn set_town_production_multiplier(self, town_production_multiplier: u16) {
        write_field!(
            self.0,
            town_production_multiplier,
            town_production_multiplier
        );
    }

    /// Store `CargoSpec::callback_mask`.
    pub(crate) fn set_callback_mask(self, callback_mask: CargoCallbackMasks) {
        write_field!(self.0, callback_mask, callback_mask);
    }

    /// Store `CargoSpec::name`.
    pub(crate) fn set_name(self, name: StringID) {
        write_field!(self.0, name, name);
    }

    /// Store `CargoSpec::name_single`.
    pub(crate) fn set_name_single(self, name_single: StringID) {
        write_field!(self.0, name_single, name_single);
    }

    /// Store `CargoSpec::units_volume`.
    pub(crate) fn set_units_volume(self, units_volume: StringID) {
        write_field!(self.0, units_volume, units_volume);
    }

    /// Store `CargoSpec::quantifier`.
    pub(crate) fn set_quantifier(self, quantifier: StringID) {
        write_field!(self.0, quantifier, quantifier);
    }

    /// Store `CargoSpec::abbrev`.
    pub(crate) fn set_abbrev(self, abbrev: StringID) {
        write_field!(self.0, abbrev, abbrev);
    }

    /// Store `CargoSpec::grffile`.
    pub(crate) fn set_grffile(self, grffile: *const GRFFile) {
        write_field!(self.0, grffile, grffile);
    }

    /// Store `CargoSpec::group`.
    pub(crate) fn set_group(self, group: *const SpriteGroup) {
        write_field!(self.0, group, group);
    }

    /// Store `CargoSpec::current_payment`.
    pub(crate) fn set_current_payment(self, current_payment: i64) {
        write_field!(self.0, current_payment, current_payment);
    }
}

impl CargoSpecRef {
    record_accessors! {
        self => self.0;
        /// `CargoSpec::sprite`: icon to display this cargo type, may be 0xFFFF (which means to
        /// resolve an action123 chain).
        both sprite, set_sprite: SpriteID;
    }

    /// `CargoSpec::GetCargoIcon`: get sprite for showing cargo of this type.
    #[must_use]
    pub fn get_cargo_icon(self) -> SpriteID {
        let mut sprite = self.sprite();
        if sprite == 0xFFFF {
            /* A value of 0xFFFF indicates we should draw a custom icon */
            sprite = get_custom_cargo_sprite(self);
        }

        if sprite == 0 {
            sprite = SPR_CARGO_GOODS;
        }

        sprite
    }
}

/// `GetLargestCargoIconSize`: get dimensions of largest cargo icon.
#[must_use]
pub fn get_largest_cargo_icon_size() -> Dimension {
    let mut size = Dimension {
        width: 0,
        height: 0,
    };
    for cs in iterate_sorted_cargo_specs() {
        let (icon, _) = get_sprite_size(cs.get_cargo_icon(), gui_zoom());
        size = maxdim(size, icon);
    }
    size
}

/// `CargoSpec::GetCargoIcon`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_icon(cs: *const CargoSpec) -> SpriteID {
    CargoSpecRef::of(cs).get_cargo_icon()
}

/// `GetLargestCargoIconSize`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_largest_cargo_icon_size(size: &mut Dimension) {
    *size = get_largest_cargo_icon_size();
}

/// `IsCargoInClass`: does cargo `cargo` have cargo class `cc`?
#[must_use]
pub fn is_cargo_in_class(cargo: CargoType, cc: CargoClasses) -> bool {
    cargo_spec_get(cargo).classes().any(cc)
}

/// `BuildCargoAcceptanceString`: build comma-separated cargo acceptance string.
///
/// `acceptance` is filled with accepted cargo, and `label` prefixes the list. Returns the string of
/// accepted cargo, or `None` if no cargo is accepted.
#[must_use]
pub fn build_cargo_acceptance_string(acceptance: &CargoArray, label: StringID) -> Option<Vec<u8>> {
    let mut line = Vec::new();

    let mut found = false;
    for cs in iterate_sorted_cargo_specs() {
        let accepted = acceptance[usize::from(cs.index().base())];
        if accepted > 0 {
            /* Add a comma between each item. */
            if found {
                append_list_separator(&mut line);
            }
            found = true;

            /* If the accepted value is less than 8, show it in 1/8:ths */
            if accepted < 8 {
                line.extend_from_slice(&get_string(
                    STR_LAND_AREA_INFORMATION_CARGO_EIGHTS,
                    [
                        Integer(u64::from(accepted)),
                        Integer(u64::from(cs.name().base())),
                    ],
                ));
            } else {
                line.extend_from_slice(&get_string(cs.name(), []));
            }
        }
    }

    found.then(|| get_string(label, [String(&line)]))
}

/// `BuildCargoAcceptanceString` for C++: append the string to `result`, a `std::string`. Zero if no
/// cargo is accepted.
///
/// # Safety
/// `acceptance` is a readable `CargoArray`, and `result` a live `std::string`.
#[expect(unsafe_code, reason = "an export over the caller's array and result")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_build_cargo_acceptance_string(
    acceptance: *const CargoArray,
    label: u32,
    result: *mut std::ffi::c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let acceptance = unsafe { &*acceptance };
    match build_cargo_acceptance_string(acceptance, StringID::from_base(label)) {
        Some(text) => {
            // SAFETY: This function's contract.
            unsafe { crate::string_services::append(result, &text) };
            1
        }
        None => 0,
    }
}

/// Native `TownAcceptanceEffect`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TownAcceptanceEffect(u8);
crate::enum_type::impl_underlying!(TownAcceptanceEffect, u8);

impl TownAcceptanceEffect {
    /// Native `TAE_BEGIN`.
    pub const TAE_BEGIN: Self = Self(0);
    /// Cargo has no effect.
    pub const TAE_NONE: Self = Self(0);
    /// Cargo behaves passenger-like.
    pub const TAE_PASSENGERS: Self = Self(1);
    /// Cargo behaves mail-like.
    pub const TAE_MAIL: Self = Self(2);
    /// Cargo behaves goods/candy-like.
    pub const TAE_GOODS: Self = Self(3);
    /// Cargo behaves water-like.
    pub const TAE_WATER: Self = Self(4);
    /// Cargo behaves food/fizzy-drinks-like.
    pub const TAE_FOOD: Self = Self(5);
    /// End of town effects.
    pub const TAE_END: Self = Self(6);
    /// Amount of town effects.
    pub const NUM_TAE: Self = Self(6);
}

/// Native `TownProductionEffect`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TownProductionEffect(u8);
crate::enum_type::impl_underlying!(TownProductionEffect, u8; to_underlying, #[cfg(test)] from_underlying);

impl TownProductionEffect {
    /// Town will not produce this cargo type.
    pub const TPE_NONE: Self = Self(0);
    /// Cargo behaves passenger-like for production.
    pub const TPE_PASSENGERS: Self = Self(1);
    /// Cargo behaves mail-like for production.
    pub const TPE_MAIL: Self = Self(2);
    /// Native `NUM_TPE`.
    pub const NUM_TPE: Self = Self(3);
    /// Invalid town production effect. Used as a sentinel to indicate if a `NewGRF` has
    /// explicitly set an effect. This does not 'exist' after cargo types are finalised.
    pub const INVALID_TPE: Self = Self(4);
}

/// Native `CargoClass`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoClass(u8);

impl CargoClass {
    /// Passengers
    pub const Passengers: Self = Self(0);
    /// Mail
    pub const Mail: Self = Self(1);
    /// Express cargo (Goods, Food, Candy, but also possible for passengers)
    pub const Express: Self = Self(2);
    /// Armoured cargo (Valuables, Gold, Diamonds)
    pub const Armoured: Self = Self(3);
    /// Bulk cargo (Coal, Grain etc., Ores, Fruit)
    pub const Bulk: Self = Self(4);
    /// Piece goods (Livestock, Wood, Steel, Paper)
    pub const PieceGoods: Self = Self(5);
    /// Liquids (Oil, Water, Rubber)
    pub const Liquid: Self = Self(6);
    /// Refrigerated cargo (Food, Fruit)
    pub const Refrigerated: Self = Self(7);
    /// Hazardous cargo (Nuclear Fuel, Explosives, etc.)
    pub const Hazardous: Self = Self(8);
    /// Covered/Sheltered Freight (Transportation in Box Vans, Silo Wagons, etc.)
    pub const Covered: Self = Self(9);
    /// Oversized (stake/flatbed wagon)
    pub const Oversized: Self = Self(10);
    /// Powderized, moist protected (powder/silo wagon)
    pub const Powderized: Self = Self(11);
    /// Not Pourable (open wagon, but not hopper wagon)
    pub const NotPourable: Self = Self(12);
    /// Potable / food / clean.
    pub const Potable: Self = Self(13);
    /// Non-potable / non-food / dirty.
    pub const NonPotable: Self = Self(14);
    /// Special bit used for livery refit tricks instead of normal cargoes.
    pub const Special: Self = Self(15);
}

/// Native `CargoClasses`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoClasses(u16);
crate::strong_typedef_type::impl_base!(CargoClasses, u16);

crate::base_bitset_type::impl_enum_bitset!(
    CargoClasses, CargoClass, u16;
    EMPTY, from_element, test, with, any, all
);

impl CargoClasses {
    /// Native `BaseBitSet::None`: test if none of the values are set; `!None()` is the
    /// no-argument `Any()`.
    #[must_use]
    pub const fn none(self) -> bool {
        self.0 == 0
    }
}

crate::base_bitset_type::impl_bitset_ops!(CargoClasses);

/// Divisor of `CargoSpec::town_production_multiplier` (`cargotype.h`).
pub const TOWN_PRODUCTION_DIVISOR: u32 = 256;

/// `SetCargoBitIterator`: the cargo-typed specialization of `SetBitIterator`.
pub struct SetCargoBitIterator(crate::bitmath_func::SetBitIterator);
impl SetCargoBitIterator {
    /// Copy the cargo mask for iteration without retaining its owner.
    #[must_use]
    pub const fn new(bitset: crate::cargo_type::CargoTypes) -> Self {
        Self(crate::bitmath_func::SetBitIterator::new(bitset.base()))
    }
}
impl Iterator for SetCargoBitIterator {
    type Item = crate::cargo_type::CargoType;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(crate::cargo_type::CargoType::from_base)
    }
}
