/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs related to industries (`industry_gui.cpp`), as far as they need the core alone: the types
//! of industries sorted by name, the texts of `NewGRF` callbacks, and what the windows change in the
//! game without a command. The windows stand in `industry_gui.rs` of `openttd-gui`.
//!
//! The static of this module is read and written on the thread that holds the game state alone.

use crate::bitmath_func::gb_u16;
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::clear_map::{ClearGround, ClearTile};
use crate::command::PostedCommand;
use crate::company_func::{current_company, set_current_company};
use crate::company_type::CompanyID;
use crate::economy_func::scale_by_cargo_scale;
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::GameState;
use crate::genworld::while_generating;
use crate::geometry_type::Point;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::industry::record::{INDUSTRY_POOL, IndustryRef, delete_industry, industry_services};
use crate::industry::resolver::{IndustriesResolverArgs, get_industry_callback};
use crate::industry::transaction::{CmdBuildIndustry, while_ignoring_restrictions};
use crate::industry::{generate_industries, recompute_production_multipliers};
use crate::industry_type::{
    INDUSTRY_ORIGINAL_NUM_INPUTS, INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryType,
};
use crate::industrytype::{IndustryBehaviour, IndustrySpecRef};
use crate::map_func::{Map, World};
use crate::network_command::CommandCallback;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, IndustryCallbackMask};
use crate::newgrf_commons::error_unknown_callback_result;
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_storage::{PersistentStorageMode, switch_mode};
use crate::newgrf_text::text_stack::get_grf_string_with_text_stack;
use crate::newgrf_text_type::GRFStringID;
use crate::services_assert::{not_reached, shared};
use crate::std_sort;
use crate::string_func::str_natural_compare;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::EncodedString;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_ERROR_CAN_T_BUILD_HERE, STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
    STR_ERROR_CAN_T_GENERATE_INDUSTRIES, STR_ERROR_MUST_FOUND_TOWN_FIRST,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town::TOWN_POOL;
use std::ptr;

/// `_sorted_industry_types`: industry types sorted by name.
static SORTED_INDUSTRY_TYPES: GameState<[IndustryType; NUM_INDUSTRYTYPES]> =
    GameState::new([IndustryType::from_base(0); NUM_INDUSTRYTYPES]);

/// `_displayed_industries`: communication from the industry chain window to the smallmap window
/// about what industries to display.
static DISPLAYED_INDUSTRIES: GameState<[bool; NUM_INDUSTRYTYPES]> =
    GameState::new([false; NUM_INDUSTRYTYPES]);

/// `NUM_INDUSTRYTYPES`, as the bound of a C array.
const NUM_INDUSTRYTYPES: usize = IndustryType::NUM_INDUSTRYTYPES.base() as usize;

/// Clear `_displayed_industries` (mark no industry type displayed).
#[expect(unsafe_code, reason = "stores to the module's static")]
pub fn reset_displayed_industries() {
    // SAFETY: The module's contract; one store, no reference survives.
    unsafe { DISPLAYED_INDUSTRIES.get().write([false; NUM_INDUSTRYTYPES]) };
}

/// Mark industry type `it` as displayed in `_displayed_industries`.
#[expect(unsafe_code, reason = "writes one entry of the module's static")]
pub fn set_displayed_industry(it: IndustryType) {
    // SAFETY: The module's contract; single element store, no reference survives.
    unsafe { (*DISPLAYED_INDUSTRIES.get())[usize::from(it.base())] = true };
}

/// Whether industry type `it` is marked displayed in `_displayed_industries`.
#[must_use]
#[expect(unsafe_code, reason = "reads one entry of the module's static")]
pub fn is_displayed_industry(it: IndustryType) -> bool {
    // SAFETY: The module's contract; single element load, no reference survives.
    unsafe { (*DISPLAYED_INDUSTRIES.get())[usize::from(it.base())] }
}

/// `_sorted_industry_types`: a copy.
#[must_use]
#[expect(unsafe_code, reason = "loads the module's static")]
pub fn sorted_industry_types() -> [IndustryType; NUM_INDUSTRYTYPES] {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { SORTED_INDUSTRY_TYPES.get().read() }
}

/// `IndustryTypeNameSorter`: sort industry types by their name.
fn industry_type_name_sorter(a: IndustryType, b: IndustryType) -> bool {
    let name = |it| get_string(IndustrySpecRef::get(it).name(), []);
    let r = str_natural_compare(&name(a), &name(b), false); // Sort by name (natural sorting).

    /* If the names are equal, sort by industry type. */
    if r != 0 { r < 0 } else { a < b }
}

/// An index of `_sorted_industry_types` as an `IndustryType`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SortIndustryTypes` counts in an IndustryType"
)]
const fn industry_type(i: usize) -> IndustryType {
    IndustryType::from_base(i as u8)
}

/// `SortIndustryTypes`: initialize the list of sorted industry types.
#[expect(unsafe_code, reason = "stores to the module's static")]
pub(crate) fn sort_industry_types() {
    /* Add each industry type to the list. */
    let mut types: [IndustryType; NUM_INDUSTRYTYPES] = std::array::from_fn(industry_type);

    /* Sort industry types by name. */
    std_sort::sort(&mut types, |&a, &b| industry_type_name_sorter(a, b));

    // SAFETY: The module's contract; one store.
    unsafe { SORTED_INDUSTRY_TYPES.get().write(types) };
}

/// `CargoSuffixType`: cargo suffix type (for which window is it requested).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoSuffixType(u8);
impl CargoSuffixType {
    /// Fund-industry window
    pub const CST_FUND: Self = Self(0);
    /// View-industry window
    pub const CST_VIEW: Self = Self(1);
    /// Industry-directory window
    pub const CST_DIR: Self = Self(2);
}

/// `CargoSuffixDisplay`: ways of displaying the cargo.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoSuffixDisplay(u8);
impl CargoSuffixDisplay {
    /// Display the cargo without sub-type (cb37 result 401).
    pub const CSD_CARGO: Self = Self(0);
    /// Display the cargo and amount (if useful), but no sub-type (cb37 result 400 or fail).
    pub const CSD_CARGO_AMOUNT: Self = Self(1);
    /// Display then cargo and supplied string (cb37 result 800-BFF).
    pub const CSD_CARGO_TEXT: Self = Self(2);
    /// Display then cargo, amount, and string (cb37 result 000-3FF).
    pub const CSD_CARGO_AMOUNT_TEXT: Self = Self(3);
}

/// `CargoSuffixInOut`: which cargoes a suffix is for.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CargoSuffixInOut(u8);
impl CargoSuffixInOut {
    /// Those that the industry produces.
    pub const CARGOSUFFIX_OUT: Self = Self(0);
    /// Those that it accepts.
    pub const CARGOSUFFIX_IN: Self = Self(1);
}

/// `CargoSuffix`: transfer storage of cargo suffix information.
#[derive(Clone, Debug)]
pub struct CargoSuffix {
    /// How to display the cargo and text.
    pub display: CargoSuffixDisplay,
    /// Cargo suffix text.
    pub text: Vec<u8>,
}
impl CargoSuffix {
    /// A display without a text.
    const fn without_text(display: CargoSuffixDisplay) -> Self {
        let text = Vec::new();
        Self { display, text }
    }
}

/// What the callbacks for the texts of an industry are asked about, which all functions of the
/// original take as arguments.
#[derive(Clone, Copy, Debug)]
pub struct IndustryTexts {
    /// The industry (none if in fund window).
    pub ind: Option<IndustryRef>,
    /// The industry type.
    pub ind_type: IndustryType,
    /// The industry spec.
    pub indspec: IndustrySpecRef,
}

/// `std::array<int32_t, 16> regs100`: the registers from 0x100 on that a callback may fill.
type Regs100 = [i32; 16];

impl IndustryTexts {
    /// `GetIndustryCallback(callback, 0, param2, ind, ind_type, tile, regs100)`, for the industry's
    /// own tile, or for none.
    fn call(self, callback: CallbackID, param2: u32) -> (u16, Regs100) {
        let mut regs100 = Regs100::default();
        let tile = self
            .ind
            .map_or(TileIndex::INVALID_TILE, IndustryRef::location_tile);
        let indus = self.ind.map_or(ptr::null_mut(), IndustryRef::as_ptr);
        let args = IndustriesResolverArgs {
            callback,
            callback_param2: param2,
            ..IndustriesResolverArgs::new(tile, indus, self.ind_type)
        };
        let registers = RegisterSpan::from(&mut regs100[..]);
        let result = get_industry_callback(industry_services().resolver(), &args, registers);
        (result, regs100)
    }

    /// The text that a callback's result names, whose parameters are the registers.
    fn misc_text(self, id: u16, regs100: &Regs100) -> Vec<u8> {
        let string = GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(id);
        get_grf_string_with_text_stack(self.indspec.grffile(), string, regs100)
    }

    /// The text that the first register names, whose parameters are the others.
    fn text_of_register(self, regs100: &Regs100) -> Vec<u8> {
        let string = GRFStringID::from_base(regs100[0].cast_unsigned());
        get_grf_string_with_text_stack(self.indspec.grffile(), string, &regs100[1..])
    }

    /// `ErrorUnknownCallbackResult(indspec->grf_prop.grfid, callback, result)`.
    fn unknown(self, callback: CallbackID, result: u16) {
        error_unknown_callback_result(self.indspec.grfid(), callback, result);
    }

    /// `GetCargoSuffix`: gets the string to display after the cargo name (using callback 37).
    ///
    /// `cargo` is the cargo for which the suffix is requested, meaning depends on presence of flag
    /// 18 in prop 1A, and `cst` the cargo suffix type (for which window is it requested).
    fn suffix_of(self, cargo: u32, cst: CargoSuffixType) -> CargoSuffix {
        const CALLBACK: CallbackID = CallbackID::CBID_INDUSTRY_CARGO_SUFFIX;
        let amount = CargoSuffix::without_text(CargoSuffixDisplay::CSD_CARGO_AMOUNT);

        if !self
            .indspec
            .callback_mask()
            .test(IndustryCallbackMask::CargoSuffix)
        {
            return amount;
        }
        let (callback, regs100) = self.call(CALLBACK, u32::from(cst.0) << 8 | cargo);
        if callback == CALLBACK_FAILED {
            return amount;
        }

        let with_text = |display, text| CargoSuffix { display, text };
        if self.indspec.grffile().grf_version() < 8 {
            if gb_u16(callback, 0, 8) == 0xFF {
                return amount;
            }
            if callback < 0x400 {
                let text = self.misc_text(callback, &regs100);
                return with_text(CargoSuffixDisplay::CSD_CARGO_AMOUNT_TEXT, text);
            }
            self.unknown(CALLBACK, callback);
            return amount;
        }

        // GRF version 8 or higher.
        match callback {
            0x400 => amount,
            0x401 => CargoSuffix::without_text(CargoSuffixDisplay::CSD_CARGO),
            0x40E => with_text(
                CargoSuffixDisplay::CSD_CARGO_TEXT,
                self.text_of_register(&regs100),
            ),
            0x40F => with_text(
                CargoSuffixDisplay::CSD_CARGO_AMOUNT_TEXT,
                self.text_of_register(&regs100),
            ),
            0..0x400 => with_text(
                CargoSuffixDisplay::CSD_CARGO_AMOUNT_TEXT,
                self.misc_text(callback, &regs100),
            ),
            0x800..0xC00 => with_text(
                CargoSuffixDisplay::CSD_CARGO_TEXT,
                self.misc_text(callback - 0x800, &regs100),
            ),
            _ => {
                self.unknown(CALLBACK, callback);
                amount
            }
        }
    }

    /// The number by which an industry with `CargoTypesUnlimited` is asked about a cargo.
    fn unlimited_cargo(self, use_input: CargoSuffixInOut, cargo: CargoType) -> u32 {
        let local_id = self.indspec.grffile().cargo_map(cargo); // should we check the value for valid?
        u32::from(local_id) << 16 | u32::from(use_input.0)
    }

    /// `GetAllCargoSuffixes`: gets all strings to display after the cargoes of industries (using
    /// callback 37).
    ///
    /// `use_input` tells whether to get suffixes for output cargoes or input cargoes, and `cst` for
    /// which window is it requested. For an invalid cargo of `cargoes` no suffix will be determined.
    #[must_use]
    pub fn get_all_cargo_suffixes<const N: usize>(
        self,
        use_input: CargoSuffixInOut,
        cst: CargoSuffixType,
        cargoes: &[CargoType; N],
    ) -> [CargoSuffix; N] {
        if self
            .indspec
            .behaviour()
            .test(IndustryBehaviour::CargoTypesUnlimited)
        {
            /* Reworked behaviour with new many-in-many-out scheme */
            return cargoes.map(|cargo| {
                if is_valid_cargo_type(cargo) {
                    self.suffix_of(self.unlimited_cargo(use_input, cargo), cst)
                } else {
                    CargoSuffix::without_text(CargoSuffixDisplay::CSD_CARGO)
                }
            });
        }

        /* Compatible behaviour with old 3-in-2-out scheme */
        let slots = old_scheme(use_input);
        std::array::from_fn(|j| match slots.clone().nth(j) {
            Some(slot) if is_valid_cargo_type(cargoes[j]) => self.suffix_of(slot, cst),
            _ => CargoSuffix::without_text(CargoSuffixDisplay::CSD_CARGO),
        })
    }

    /// `GetCargoSuffix`: gets the strings to display after the cargo of industries (using callback
    /// 37).
    ///
    /// `use_input` tells whether to get suffixes for output cargo or input cargo, and `cst` for which
    /// window is it requested. For an invalid `cargo` no suffix will be determined. `slot` is the
    /// accepts/produced slot number, used for old-style 3-in/2-out industries.
    #[must_use]
    pub fn get_cargo_suffix(
        self,
        use_input: CargoSuffixInOut,
        cst: CargoSuffixType,
        cargo: CargoType,
        slot: usize,
    ) -> CargoSuffix {
        let none = CargoSuffix::without_text(CargoSuffixDisplay::CSD_CARGO);
        if !is_valid_cargo_type(cargo) {
            return none;
        }
        if self
            .indspec
            .behaviour()
            .test(IndustryBehaviour::CargoTypesUnlimited)
        {
            return self.suffix_of(self.unlimited_cargo(use_input, cargo), cst);
        }
        let slot = old_scheme(use_input).nth(slot);
        slot.map_or(none, |slot| self.suffix_of(slot, cst))
    }

    /// The additional text of a window, by `CBID_INDUSTRY_FUND_MORE_TEXT` or
    /// `CBID_INDUSTRY_WINDOW_MORE_TEXT`, and empty if there is none.
    #[must_use]
    pub fn get_more_text(self, callback: CallbackID) -> Vec<u8> {
        let (callback_res, regs100) = self.call(callback, 0);
        match callback_res {
            CALLBACK_FAILED | 0x400 => Vec::new(),
            0x40F => self.text_of_register(&regs100),
            0..0x400 => self.misc_text(callback_res, &regs100),
            _ => {
                self.unknown(callback, callback_res);
                Vec::new()
            }
        }
    }
}

/// The numbers by which an industry of the old 3-in-2-out scheme is asked about its slots: the
/// accepted cargoes first, and the produced ones behind them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's constants are uint8_t"
)]
fn old_scheme(use_input: CargoSuffixInOut) -> std::ops::Range<u32> {
    const INPUTS: u32 = INDUSTRY_ORIGINAL_NUM_INPUTS as u32;
    const OUTPUTS: u32 = INDUSTRY_ORIGINAL_NUM_OUTPUTS as u32;
    match use_input {
        CargoSuffixInOut::CARGOSUFFIX_OUT => {
            /* Handle INDUSTRY_ORIGINAL_NUM_OUTPUTS cargoes */
            INPUTS..INPUTS + OUTPUTS
        }
        CargoSuffixInOut::CARGOSUFFIX_IN => {
            /* Handle INDUSTRY_ORIGINAL_NUM_INPUTS cargoes */
            0..INPUTS
        }
        _ => not_reached(),
    }
}

/// Show an error if no town exists at all, below the text `summary` and at a place. Returns whether
/// there is none.
fn no_town_exists(summary: impl FnOnce() -> EncodedString, pt: Point) -> bool {
    if TOWN_POOL.num_items() != 0 {
        return false;
    }
    show_error_message(
        &summary(),
        &get_encoded_string(STR_ERROR_MUST_FOUND_TOWN_FIRST, &[]),
        WarningLevel::WL_INFO,
        pt.x,
        pt.y,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
    true
}

/// The confirmed half of `AskManyRandomIndustriesCallback`: create random industries in the scenario
/// editor.
#[expect(
    unsafe_code,
    reason = "the process-lifetime tables of the generation, without its frame"
)]
pub fn create_many_random_industries() {
    let summary = || get_encoded_string(STR_ERROR_CAN_T_GENERATE_INDUSTRIES, &[]);
    if no_town_exists(summary, Point { x: 0, y: 0 }) {
        return;
    }
    while_generating(|| {
        switch_mode(PersistentStorageMode::PSM_ENTER_GAMELOOP, false);
        let world = crate::command_post::world();
        // SAFETY: Both tables live for the process. C++ writes to the frame only when the player
        // aborts a generation. Its progress calls return at once without modal progress, during
        // which no window can be clicked, so there is no frame and nothing is aborted.
        unsafe {
            generate_industries(
                ptr::null_mut(),
                &*world.industry,
                &*world.industry_generation,
            );
        }
        switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, false);
    });
}

/// The confirmed half of `AskRemoveAllIndustriesCallback`: remove all industries in the scenario
/// editor.
#[expect(unsafe_code, reason = "deletes the live items of the pool")]
pub fn remove_all_industries() {
    for industry in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held. The pool is read again at each step.
        unsafe { delete_industry(industry, industry_services()) };
    }

    /* Clear farmland. */
    let world = World::new(shared());
    for tile in Map::iterate(world.map_size()) {
        if world.kind(tile) == TileType::MP_CLEAR
            && ClearTile::new(&world, tile).get_clear_ground() == ClearGround::CLEAR_FIELDS
        {
            world.make_clear(tile, ClearGround::CLEAR_GRASS, 3);
        }
    }

    mark_whole_screen_dirty();
}

/// What `BuildIndustryWindow::OnPlaceObject` does in the scenario editor: build an industry for
/// nobody and without the restrictions of a game.
///
/// `indsp` is the spec of its type. `pt` is the place of an error. Returns false if
/// there is no town, for which it only shows an error.
#[must_use]
pub fn build_industry_in_editor(
    build: CmdBuildIndustry,
    indsp: IndustrySpecRef,
    pt: Point,
) -> bool {
    /* Show error if no town exists at all */
    let summary = || {
        let name = Integer(indsp.name().base().into());
        get_encoded_string(STR_ERROR_CAN_T_BUILD_HERE, &[name])
    };
    if no_town_exists(summary, pt) {
        return false;
    }

    let old_company = current_company();
    set_current_company(CompanyID::OWNER_NONE);
    while_generating(|| {
        while_ignoring_restrictions(|| {
            build.post(
                STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
                CommandCallback::NONE,
            );
        });
    });
    set_current_company(old_company);
    true
}

/// `UpdateIndustryProduction`: after a change of its level or of a rate, let an industry have
/// produced in the last month what it will from now on.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the scaled amount in a uint16_t"
)]
pub fn update_industry_production(i: IndustryRef) {
    if IndustrySpecRef::get(i.r#type()).uses_original_economy() {
        recompute_production_multipliers(i.as_ptr(), industry_services());
    }

    for (slot, p) in i.produced_slots().enumerate() {
        if is_valid_cargo_type(p.cargo) {
            let production = scale_by_cargo_scale(8 * u32::from(p.rate), false);
            i.set_last_month_production(slot, production as u16);
        }
    }
}
