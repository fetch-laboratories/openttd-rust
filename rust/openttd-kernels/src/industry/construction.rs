/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry initialization, tile planting and nearby-station policy. World callbacks can
//! inspect partially initialized industries.
use super::{
    AcceptedCargo, Industry, IndustryControlFlags, ProducedCargo, Services, SpecHandle,
    TransactionContext, accepted, produced,
};
use crate::base_station_base;
use crate::bitmath_func::gb;
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::gfx_type::Colours;
use crate::newgrf_commons::error_unknown_callback_result;
use crate::water_map::WaterClass;
use crate::window_func::set_window_dirty;
use crate::window_type::{WindowClass, WindowNumber};

use crate::history::update_valid_history;
use crate::history_type::{HISTORY_YEAR, LAST_MONTH};
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryAnimationTrigger, IndustryGfx, IndustryID, IndustryType,
};
use crate::industrytype::{
    IndustryBehaviour, IndustryBehaviours, IndustryConstructionType, get_industry_spec,
    get_industry_tile_spec,
};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::CALLBACK_FAILED;
use crate::newgrf_callbacks::{CallbackID, IndustryCallbackMask, IndustryCallbackMasks};
use crate::tile_type::TileIndex;

/// One `IndustrySpec::layouts` entry, read in place.
pub use crate::industrytype::Layout as LayoutHandle;
pub use crate::town_type::TownHandle;
/// Tile `n` of a layout as an offset and gfx.
pub(crate) fn layout_tile(layout: *const LayoutHandle, n: usize) -> LayoutTile {
    let tile = unsafe { (*layout).as_slice()[n] };
    LayoutTile {
        x: tile.ti.x,
        y: tile.ti.y,
        gfx: tile.gfx,
    }
}
#[repr(C)]
pub struct CargoLists {
    pub produced: [u8; INDUSTRY_NUM_OUTPUTS],
    pub accepted: [u8; INDUSTRY_NUM_INPUTS],
}
#[repr(C)]
pub struct LayoutTile {
    pub x: i16,
    pub y: i16,
    pub gfx: u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ConstructionRequest {
    pub layout: *const LayoutHandle,
    pub town: *const TownHandle,
    pub layout_index: usize,
    pub tile: u32,
    pub size_x: u32,
    pub size_y: u32,
    pub random_bits: u16,
    pub kind: u8,
    pub founder: u8,
}
#[repr(C)]
#[derive(Debug)]
pub struct ConstructionServices {
    pub clear_tile: unsafe extern "C" fn(u32, u16),
    pub make_industry: unsafe extern "C" fn(u32, u16, u16, u32, u8),
    pub set_construction_counter: unsafe extern "C" fn(u32, u8),
    pub set_construction_stage: unsafe extern "C" fn(u32, u8),
    pub translated_gfx: unsafe extern "C" fn(u16) -> u16,
}
/// `PopulateStationsNearby`: populate an industry's list of nearby stations, and the
/// stations' lists of nearby industries.
fn populate(i: *mut Industry, id: IndustryID, s: &Services) {
    let cc = crate::station::Ctx::from_shared(s.shared());
    let neutral = super::neutral_station(i);
    if !neutral.is_null() && !s.shared().settings().station_serve_neutral() {
        // Industry has a neutral station. Use it and ignore any other nearby stations.
        // SAFETY: Live industry and station; immediate mutations.
        unsafe {
            (*super::stations_near(i)).insert(neutral, base_station_base::index(neutral));
            crate::station::set_neutral_industry(neutral, i, id);
        }
        return;
    }
    crate::station::for_all_stations_around_tiles(super::location(i), &cc, |st, tile| {
        if !super::tile_belongs_to_industry(&crate::map_func::World::new(s.shared()), tile, id) {
            return false;
        }
        // SAFETY: A live industry; immediate mutation.
        unsafe { (*super::stations_near(i)).insert(st.station, st.id) };
        crate::station::add_industry_to_deliver(st.station, i, tile, &cc);
        false
    });
}
/// `GetIndustryCallback(callback, param1, param2, i, i->type, INVALID_TILE)`, the form
/// `DoCreateNewIndustry` calls.
fn industry_callback(
    r: &super::resolver::ResolverServices,
    i: *mut Industry,
    callback: CallbackID,
    param1: u32,
    param2: u32,
) -> u16 {
    super::resolver::get_industry_callback(
        r,
        &super::resolver::IndustriesResolverArgs {
            callback,
            callback_param1: param1,
            callback_param2: param2,
            ..super::resolver::IndustriesResolverArgs::new(
                TileIndex::INVALID_TILE,
                i,
                super::industry_type(i),
            )
        },
        crate::newgrf_spritegroup::RegisterSpan::EMPTY,
    )
}
/// The `CBID_INDUSTRY_INPUT_CARGO_TYPES` or `CBID_INDUSTRY_OUTPUT_CARGO_TYPES` branch of
/// `DoCreateNewIndustry`; `output` selects the produced list.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DoCreateNewIndustry's cargo-type callbacks keep the original's implicit C++ integer conversions"
)]
fn cargo_callbacks(
    i: *mut Industry,
    indspec: *const SpecHandle,
    lists: &CargoLists,
    output: bool,
    r: &super::resolver::ResolverServices,
) {
    let shared = r.shared();
    let callback = if output {
        CallbackID::CBID_INDUSTRY_OUTPUT_CARGO_TYPES
    } else {
        CallbackID::CBID_INDUSTRY_INPUT_CARGO_TYPES
    };
    // Clear all input or output cargo types.
    // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
    unsafe {
        if output {
            (*i).produced.clear();
        } else {
            (*i).accepted.clear();
        }
    }
    // Query actual types.
    let unlimited = IndustryBehaviours::from_base(unsafe { (*indspec).behaviour })
        .test(IndustryBehaviour::CargoTypesUnlimited);
    let maxcargoes = if unlimited {
        if output {
            INDUSTRY_NUM_OUTPUTS
        } else {
            INDUSTRY_NUM_INPUTS
        }
    } else if output {
        INDUSTRY_ORIGINAL_NUM_OUTPUTS
    } else {
        INDUSTRY_ORIGINAL_NUM_INPUTS
    };
    for j in 0..maxcargoes {
        let res = industry_callback(r, i, callback, j as u32, 0);
        if res == CALLBACK_FAILED || gb(u32::from(res), 0, 8) == u32::from(u8::MAX) {
            break;
        }
        // SAFETY: A spec's file is live until the loader's next reset.
        let grffile = unsafe {
            crate::newgrf::GRFFileRef::of(shared, (*indspec).grf_prop.props.grffile.cast())
        };
        if grffile.grf_version() >= 8 && res >= 0x100 {
            unsafe {
                error_unknown_callback_result((*indspec).grf_prop.props.grfid, callback, res);
            };
            break;
        }
        let cargo = crate::cargo_registry::get_cargo_translation(
            gb(u32::from(res), 0, 8) as u8,
            grffile,
            false,
        );
        // Industries without "unlimited" cargo types support depend on the specific
        // order/slots of cargo types. They need to be able to blank out specific slots
        // without aborting the callback sequence, and solve this by returning undefined
        // cargo indexes. Skip these.
        if !is_valid_cargo_type(cargo) && !unlimited {
            // As slots are allocated as needed now, this means we do need to add a slot
            // for the invalid cargo.
            // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
            unsafe {
                if output {
                    (*i).produced
                        .push(ProducedCargo::new(CargoType::INVALID_CARGO));
                } else {
                    (*i).accepted
                        .push(AcceptedCargo::new(CargoType::INVALID_CARGO));
                }
            }
            continue;
        }
        // Verify valid cargo.
        let is_listed = if output {
            lists.produced.contains(&cargo.base())
        } else {
            lists.accepted.contains(&cargo.base())
        };
        if !is_listed {
            // Cargo not in spec, error in NewGRF.
            unsafe {
                error_unknown_callback_result((*indspec).grf_prop.props.grfid, callback, res);
            };
            break;
        }
        // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
        let duplicate = unsafe {
            if output {
                (0..j).any(|n| (*produced(i, n)).cargo == cargo)
            } else {
                (0..j).any(|n| (*accepted(i, n)).cargo == cargo)
            }
        };
        if duplicate {
            // Duplicate cargo.
            unsafe {
                error_unknown_callback_result((*indspec).grf_prop.props.grfid, callback, res);
            };
            break;
        }
        // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
        unsafe {
            if output {
                (*i).produced.push(ProducedCargo::new(cargo));
            } else {
                (*i).accepted.push(AcceptedCargo::new(cargo));
            }
        }
    }
}
/// `DoCreateNewIndustry`: put an industry on the map. `request` carries the north tile,
/// type, layout and its index, nearest town, founder (`OWNER_NONE` in case of random
/// construction) and initial random bits; `context` carries the transaction's services.
///
/// # Safety
/// Live newly allocated industry, builder and immutable request/spec/layout.
/// Resolver and world callbacks
/// may reenter; raw scalar/slot access ends before every such call. Panics abort.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DoCreateNewIndustry keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "DoCreateNewIndustry is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
pub(crate) unsafe fn do_create_new_industry(
    i: *mut Industry,
    request: &ConstructionRequest,
    context: &TransactionContext,
) {
    let req = *request;
    let prod = unsafe { &*context.production };
    let cons = unsafe { &*context.construction };
    let (tile, kind, id) = (
        TileIndex::from_base(req.tile),
        IndustryType::from_base(req.kind),
        super::industry_index(i),
    );
    let map = crate::map_func::Map::from_log_x(req.size_x.ilog2());
    let indspec = get_industry_spec(kind);
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).location.tile = tile;
        (*i).location.w = 1;
        (*i).location.h = 1;
        (*i).r#type = kind;
        super::industry_registry_insert(context.builder, kind, id);
    }
    let lists = unsafe {
        CargoLists {
            produced: (*indspec).produced_cargo,
            accepted: (*indspec).accepts_cargo,
        }
    };
    let mut produced_count = 0;
    for (index, cargo) in lists.produced.iter().enumerate() {
        if is_valid_cargo_type(CargoType::from_base(*cargo)) {
            produced_count = index + 1;
        }
    }
    for index in 0..produced_count {
        // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
        unsafe {
            (*i).produced.push(ProducedCargo::new(CargoType::from_base(
                lists.produced[index],
            )));
        }
        // SAFETY: A live slot of the industry under the game-state mutex; one field-sized store.
        unsafe { (*produced(i, index)).rate = (*indspec).production_rate[index] };
    }
    let mut accepted_count = 0;
    for (index, cargo) in lists.accepted.iter().enumerate() {
        if is_valid_cargo_type(CargoType::from_base(*cargo)) {
            accepted_count = index + 1;
        }
    }
    for index in 0..accepted_count {
        // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
        unsafe {
            (*i).accepted.push(AcceptedCargo::new(CargoType::from_base(
                lists.accepted[index],
            )));
        }
    }
    let callbacks = IndustryCallbackMasks::from_base(unsafe { (*indspec).callback_mask });
    // Randomize initial production if non-original economy is used and there are no
    // production related callbacks.
    if !super::uses_original_economy(callbacks, prod.economy_type()) {
        for slot in 0..super::produced_count(i) {
            let random = prod.shared().random_range(256);
            let p = produced(i, slot);
            let rate = unsafe { u32::from((*p).rate) };
            // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
            unsafe {
                (*p).rate = crate::math::clamp_to_u8(i64::from(
                    random.wrapping_add(128).wrapping_mul(rate) >> 8,
                ));
            }
        }
    }
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).town = req.town.cast_mut();
        (*i).owner = Owner::OWNER_NONE;
    }
    let random = prod.shared().random() as u16;
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).random_colour = Colours::from_underlying(gb(u32::from(random), 0, 4) as u8);
        (*i).counter = gb(u32::from(random), 4, 12) as u16;
        (*i).random = req.random_bits;
        (*i).was_cargo_delivered = 0;
    }
    super::set_last_prod_year(i, crate::timer_game_common::economy_year());
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).founder = CompanyID::from_base(req.founder);
        (*i).ctlflags = IndustryControlFlags::EMPTY;
    }
    let date = crate::timer_game_common::calendar_date();
    // SAFETY: A live industry under the game-state mutex; one field-sized store.
    unsafe { (*i).construction_date = date };
    let construction_type = if (prod.environment().editor)() {
        IndustryConstructionType::ICT_SCENARIO_EDITOR
    } else if crate::genworld::generating() {
        IndustryConstructionType::ICT_MAP_GENERATION
    } else {
        IndustryConstructionType::ICT_NORMAL_GAMEPLAY
    };
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).construction_type = construction_type.to_underlying();
        // Adding 1 here makes it conform to specs of var44 of varaction2 for industries:
        // 0 = created prior of newindustries, else chosen layout + 1.
        (*i).selected_layout = req.layout_index.wrapping_add(1) as u8;
        (*i).exclusive_supplier = Owner::INVALID_OWNER;
        (*i).exclusive_consumer = Owner::INVALID_OWNER;
        (*i).prod_level = super::PRODLEVEL_DEFAULT;
    }
    // Call callbacks after the regular fields got initialised.
    if callbacks.test(IndustryCallbackMask::ProdChangeBuild) {
        let random = prod.shared().random();
        let res = industry_callback(
            prod.resolver(),
            i,
            CallbackID::CBID_INDUSTRY_PROD_CHANGE_BUILD,
            0,
            random,
        );
        if res != CALLBACK_FAILED {
            if (u16::from(super::PRODLEVEL_MINIMUM)..=u16::from(super::PRODLEVEL_MAXIMUM))
                .contains(&res)
            {
                // SAFETY: A live industry under the game-state mutex; no reference spans a call.
                unsafe {
                    (*i).prod_level = res as u8;
                }
                super::recompute_production_multipliers(i, prod);
            } else {
                unsafe {
                    error_unknown_callback_result(
                        (*indspec).grf_prop.props.grfid,
                        CallbackID::CBID_INDUSTRY_PROD_CHANGE_BUILD,
                        res,
                    );
                };
            }
        }
    }
    if crate::genworld::generating() {
        if callbacks.test(IndustryCallbackMask::Production256Ticks) {
            super::industry_production_callback(i, 1, prod);
            for slot in 0..super::produced_count(i) {
                let p = produced(i, slot);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if is_valid_cargo_type(unsafe { (*p).cargo }) {
                    let waiting = unsafe { u32::from((*p).waiting) };
                    let production = unsafe { (prod.scale_cargo)(waiting.wrapping_mul(8)) };
                    // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
                    unsafe {
                        (*produced(i, slot)).history[usize::from(LAST_MONTH)].production =
                            production as u16;
                    }
                }
                // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
                unsafe {
                    (*produced(i, slot)).waiting = 0;
                }
            }
        }
        for slot in 0..super::produced_count(i) {
            let p = produced(i, slot);
            // SAFETY: A live slot of a live industry, under the game-state mutex; one
            // field-sized load.
            if is_valid_cargo_type(unsafe { (*p).cargo }) {
                let rate = unsafe { u32::from((*p).rate) };
                let production = unsafe { (prod.scale_cargo)(rate.wrapping_mul(8)) };
                let p = produced(i, slot);
                // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
                unsafe {
                    (*p).history[usize::from(LAST_MONTH)].production = (*p).history
                        [usize::from(LAST_MONTH)]
                    .production
                    .wrapping_add(production as u16);
                }
            }
        }
        let month = crate::timer_game_common::economy_month();
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            (*i).valid_history =
                update_valid_history((*i).valid_history, &HISTORY_YEAR, u32::from(month));
        }
    }
    if callbacks.test(IndustryCallbackMask::DecideColour) {
        let res = industry_callback(
            prod.resolver(),
            i,
            CallbackID::CBID_INDUSTRY_DECIDE_COLOUR,
            0,
            0,
        );
        if res != CALLBACK_FAILED {
            if gb(u32::from(res), 4, 11) != 0 {
                unsafe {
                    error_unknown_callback_result(
                        (*indspec).grf_prop.props.grfid,
                        CallbackID::CBID_INDUSTRY_DECIDE_COLOUR,
                        res,
                    );
                }
            }
            // SAFETY: The industry being made; one field-sized store.
            unsafe {
                (*i).random_colour = Colours::from_underlying(gb(u32::from(res), 0, 4) as u8);
            }
        }
    }
    if callbacks.test(IndustryCallbackMask::InputCargoTypes) {
        cargo_callbacks(i, indspec, &lists, false, prod.resolver());
    }
    if callbacks.test(IndustryCallbackMask::OutputCargoTypes) {
        cargo_callbacks(i, indspec, &lists, true, prod.resolver());
    }
    // Plant the tiles.
    let count = unsafe { (*req.layout).len() };
    for slot in 0..count {
        let it = layout_tile(req.layout, slot);
        let cur_tile = TileIndex::from_base(
            tile.base()
                .wrapping_add(map.diff(i32::from(it.x), i32::from(it.y)).cast_unsigned()),
        );
        if IndustryGfx::from_base(it.gfx) != IndustryGfx::GFX_WATERTILE_SPECIALCHECK {
            let mut location = super::location(i);
            location.add(cur_tile, map);
            // SAFETY: The live industry; one field-sized store.
            unsafe { (*i).location = location };
            let world = crate::map_func::World::new(prod.shared());
            let wc = if world.is_water_tile(cur_tile) {
                world.get_water_class(cur_tile)
            } else {
                WaterClass::Invalid
            };
            unsafe {
                (cons.clear_tile)(
                    cur_tile.base(),
                    DoCommandFlags::from_element(DoCommandFlag::Execute)
                        .with(DoCommandFlags::from_element(
                            DoCommandFlag::NoTestTownRating,
                        ))
                        .with(DoCommandFlags::from_element(
                            DoCommandFlag::NoModifyTownRating,
                        ))
                        .base(),
                );
            }
            let random = prod.shared().random();
            unsafe {
                (cons.make_industry)(
                    cur_tile.base(),
                    id.base(),
                    it.gfx,
                    random,
                    wc.to_underlying(),
                );
            }
            if crate::genworld::generating() {
                unsafe {
                    (cons.set_construction_counter)(cur_tile.base(), 3);
                    (cons.set_construction_stage)(cur_tile.base(), 2);
                }
            }
            // `it.gfx` is stored in the map. But the translated ID `cur_gfx` is the
            // interesting one.
            let cur_gfx = IndustryGfx::from_base(unsafe { (cons.translated_gfx)(it.gfx) });
            let its = get_industry_tile_spec(cur_gfx);
            if AnimationStatus::from_underlying(unsafe { (*its).animation.status })
                != AnimationStatus::NoAnimation
            {
                crate::animated_tile::add_animated_tile(cur_tile, true);
            }
        }
    }
    // Call callbacks after all tiles have been created.
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    super::lifecycle::tiles(super::location(i), req.size_x, |cur_tile| unsafe {
        if super::tile_belongs_to_industry(
            &crate::map_func::World::new(prod.shared()),
            cur_tile,
            id,
        ) {
            // There are no shared random bits, consistent with "MakeIndustryTileBigger"
            // in tile loop. So, trigger tiles individually; `first_call` adds 0x100.
            super::trigger_industry_tile_animation(
                cur_tile,
                IndustryAnimationTrigger::ConstructionStageChanged,
                0x100,
                prod,
            );
        }
    });
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    let kind = unsafe { (*i).r#type };
    let behaviour = IndustryBehaviours::from_base(unsafe { (*get_industry_spec(kind)).behaviour });
    if behaviour.test(IndustryBehaviour::PlantOnBuild) {
        let map = super::Map {
            size_x: req.size_x,
            size_y: req.size_y,
            landscape: 0,
        };
        for _ in 0..50 {
            // Only the shared service table is borrowed across map/RNG calls.
            // Initialization observes landscape at the original plant branches.
            super::plant_random_farm_field(i, id, map, prod, &|| {
                prod.shared().settings().landscape()
            });
        }
    }
    unsafe {
        (prod.directory_dirty)(
            super::IndustryDirectoryInvalidateWindowData::IDIWD_FORCE_REBUILD.to_underlying(),
        );
        set_window_dirty(WindowClass::WC_BUILD_INDUSTRY, WindowNumber::from_base(0));
    }
    if !crate::genworld::generating() {
        populate(i, id, prod);
    }
}
