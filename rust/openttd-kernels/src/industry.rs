/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry cargo, history, production and builder control over the pool's records
//! (`industry/record.rs`). Construction, destruction, cargo distribution and `NewGRF` resolution
//! may revisit an industry, so no reference to one survives a world service. Slot growth
//! invalidates views exactly as the original vector does; history allocations stay stable until
//! their slot is removed.
#![allow(unsafe_code)]
use crate::base_station_base::BaseStation;
use crate::bitmath_func::{gb, has_bit, sb};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, Owner};
use crate::economy_func::economy_is_in_recession;
use crate::economy_func::scale_by_cargo_scale;
use crate::economy_type::EconomyType;
use crate::game_state::GameState;
use crate::history::{get_and_reset_accumulated_average, rotate_history, update_valid_history};
use crate::history_type::{HISTORY_YEAR, LAST_MONTH, THIS_MONTH};
use crate::industry_type::{
    IndustryAnimationTrigger, IndustryID, IndustryRandomTrigger, IndustryType,
};
use crate::industrytype::{
    INDUSTRYLIFE_BLACK_HOLE, IndustryBehaviour, IndustryBehaviours, IndustryLifeType,
    IndustryLifeTypes, IndustrySpec, behaviour, callback_mask, get_industry_spec,
};
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, IndustryCallbackMask, IndustryCallbackMasks,
};
use crate::newgrf_commons::convert_boolean_callback;
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::newgrf_spritegroup::RegisterSpan;
use crate::news_func::{add_industry_news_item, add_tile_news_item};
use crate::news_type::NewsType;
use crate::random_func::chance16_i;
use crate::script_event_types::ScriptEvent;
use crate::services_assert::native_assert;
use crate::settings_type::{settings_client, settings_game};
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_FORMAT_INDUSTRY_NAME, STR_LAST_STRINGID, STR_NEWGRF_BUGGY,
    STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
    STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH,
    STR_NULL, STR_TOWN_NAME,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::timer_game_tick::tick_counter;
use crate::timer_game_tick::{DAY_TICKS, INDUSTRY_CUT_TREE_TICKS, INDUSTRY_PRODUCE_TICKS};
use crate::viewport::mark_tile_dirty_by_tile;
use crate::window_func::{invalidate_window_data, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr;
pub(crate) mod definitions;
pub(crate) mod draw;
pub(crate) mod record;
pub use record::{AcceptedCargo, AcceptedHistory, Industry, ProducedCargo, ProducedHistory};
pub(crate) use record::{
    INDUSTRY_POOL, clear_all_industry_cached_names, delete_industry, get_by_tile,
    industry_services, is_valid_id,
};
pub mod resolver;
pub(crate) mod transaction;
pub use transaction::{ConflictKinds, TransactionContext};
pub(crate) mod commands;
pub use commands::IndustryCost;
pub(crate) use commands::change_tile_owner_industry;
pub(crate) mod tile;
pub(crate) use tile::{
    TerraformServices, clear_tile_industry, get_foundation_industry, terraform_tile_industry,
    tile_loop,
};
pub use tile::{TileAcceptance, TilePolicyServices, TileServices};
mod construction;
pub use construction::{CargoLists, ConstructionRequest, LayoutHandle, LayoutTile};
pub(crate) use construction::{do_create_new_industry, layout_tile};
pub(crate) mod generation;
pub use generation::{GenerationServices, OpenTTDIndustryGenerationContext, SpecHandle};
pub(crate) use generation::{check_industries, generate_industries};
pub(crate) mod policy;
pub use policy::Servicing;
use policy::{advertise, servicing, total};
pub(crate) use policy::{
    get_construction_cost, is_processing_industry, is_raw_industry, random_industry, removal_cost,
    uses_original_economy,
};
#[cfg(test)]
mod evidence_tests;
mod lifecycle;
pub(crate) use lifecycle::{
    trigger_industry_animation, trigger_industry_randomisation, trigger_industry_tile_animation,
    trigger_industry_tile_randomisation,
};
const TYPES: usize = IndustryType::NUM_INDUSTRYTYPES.base() as usize;
/// The industry's nearby station set, for immediate borrows only.
pub(crate) fn stations_near(i: *mut Industry) -> *mut crate::station::StationList {
    // SAFETY: A live industry, supplied by the caller.
    unsafe { &raw mut (*i).stations_near }
}
/// `Industry::index`.
pub(crate) fn index(i: *const Industry) -> IndustryID {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*i).index }
}
/// `Industry::neutral_station`.
pub(crate) fn neutral_station(i: *const Industry) -> *mut BaseStation {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*i).neutral_station }
}
/// `Industry::town`.
pub(crate) fn town(i: *const Industry) -> *mut Town {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*i).town }
}
crate::raw_field::record_accessors! {
    i: Industry => i;
    /// `Industry::random_colour`: randomized colour of the industry, for display purpose.
    get random_colour: crate::gfx_type::Colours;
}
crate::raw_field::record_accessors! {
    i: Industry => i, location;
    /// `Industry::location.tile`: the industry's northern tile.
    get tile: TileIndex;
}
/// `Industry::location`.
pub(crate) fn location(i: *const Industry) -> TileArea {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*i).location }
}
/// `Industry::TileBelongsToIndustry`: check if a given tile belongs to the industry with
/// this index; the index is read only from an industry tile.
pub(crate) fn tile_belongs_to_industry(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    index: IndustryID,
) -> bool {
    world.is_tile_type(tile, TileType::MP_INDUSTRY) && world.get_industry_index(tile) == index
}
/// `Industry::IsCargoAccepted()`: any slot holds a valid cargo.
pub(crate) fn is_cargo_accepted(i: *mut Industry) -> bool {
    (0..accepted_count(i)).any(|slot| is_valid_cargo_type(accepted_cargo(i, slot)))
}
/// `for (const auto &a : i->accepted)`: visit each accepted slot's cargo in slot order.
pub(crate) fn for_each_cargo_accepted(i: *mut Industry, mut visit: impl FnMut(CargoType)) {
    for slot in 0..accepted_count(i) {
        visit(accepted_cargo(i, slot));
    }
}
/// `Industry::IsCargoProduced()`: any slot holds a valid cargo.
pub(crate) fn is_cargo_produced(i: *mut Industry) -> bool {
    (0..produced_count(i)).any(|slot| is_valid_cargo_type(produced_cargo(i, slot)))
}
/// `for (const auto &p : i->produced)`: visit each produced slot's cargo in slot order.
pub(crate) fn for_each_cargo_produced(i: *mut Industry, mut visit: impl FnMut(CargoType)) {
    for slot in 0..produced_count(i) {
        visit(produced_cargo(i, slot));
    }
}
/// `IndustryTypeBuildData`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct BuildFields {
    /// Relative probability of building this industry.
    pub probability: u32,
    /// Smallest number of industries that should exist (either 0 or 1).
    pub min_number: u8,
    /// Desired number of industries of this type.
    pub target_count: u16,
    /// Starting number of turns to wait (copied to `wait_count`).
    pub max_wait: u16,
    /// Number of turns to wait before trying to build again.
    pub wait_count: u16,
}
/// `IndustryBuildData` (data for managing the number and type of industries in the game),
/// with the industry fields of `_economy` and the lumber mill sound state.
#[repr(C)]
pub struct BuilderFields {
    /// Industry build data for every industry type.
    pub builddata: [BuildFields; TYPES],
    /// Number of wanted industries (bits 31-16), and a fraction (bits 15-0).
    pub wanted_inds: u32,
    /// `_economy.industry_daily_change_counter`: bits 31-16 are number of industry to be
    /// performed, 15-0 are fractional collected daily
    pub daily_counter: u32,
    /// `_economy.industry_daily_increment`: the value which will increment
    /// `industry_daily_change_counter`. Computed value. NOSAVE
    pub daily_increment: u32,
    /// `_industry_sound_tile`
    pub sound_tile: u32,
    /// `_industry_sound_ctr`
    pub sound_ctr: u8,
}
pub struct Builder {
    fields: BuilderFields,
    /// `Industry::industries`: the industry IDs of each type, in ascending order.
    registry: [Vec<IndustryID>; TYPES],
}
/// `_industry_builder` with `Industry::industries`: the in-game manager of industries, which
/// lives for the process. No borrow of the registry spans a callback, a resolver or a deletion.
static INDUSTRY_BUILDER: GameState<Builder> = GameState::new(Builder {
    fields: BuilderFields {
        builddata: [BuildFields {
            probability: 0,
            min_number: 0,
            target_count: 0,
            max_wait: 0,
            wait_count: 0,
        }; TYPES],
        wanted_inds: 0,
        daily_counter: 0,
        daily_increment: 0,
        sound_tile: 0,
        sound_ctr: 0,
    },
    registry: [const { Vec::new() }; TYPES],
});

/// Spec facts of one industry's type, read together as the original did.
#[derive(Clone, Copy)]
pub struct Observation {
    pub i: *mut Industry,
    pub behaviour: IndustryBehaviours,
    pub callbacks: IndustryCallbackMasks,
    pub life: IndustryLifeTypes,
    pub kind: IndustryType,
    pub up_text: StringID,
    pub down_text: StringID,
    pub closure_text: StringID,
}
/// Map facts constant for one entry.
#[derive(Clone, Copy)]
pub struct Map {
    pub size_x: u32,
    pub size_y: u32,
}
crate::abi::service_table! {
    fn abi_service_table;
    /// Typed `noexcept` C++ services. Each is a world leaf;
    /// construction and commands return values at the original call site.
    "OpenTTDIndustryServices" ["industry"] => pub struct Services {
        pub resolver: *const resolver::ResolverServices,
        pub shared: *const crate::services::Services,
    }
}
impl Services {
    /// The immutable shared table outlives every synchronous industry entry.
    pub(crate) fn shared(&self) -> &crate::services::Services {
        unsafe { &*self.shared }
    }
    /// The industry resolver table.
    pub(crate) fn resolver(&self) -> &resolver::ResolverServices {
        // SAFETY: The resolver table lives for the process.
        unsafe { &*self.resolver }
    }
    /// Whether the native build asserts, read from this entry's map descriptor: the policy
    /// of `native_assert!(s.assertions() => …)`.
    pub(crate) fn assertions(&self) -> bool {
        crate::map_func::World::new(self.shared()).assertions()
    }
    /// `ScaleByMapSize`: `Map::ScaleBySize(n)`.
    pub(crate) fn scale_by_map_size(&self, n: u32) -> u32 {
        let world = crate::map_func::World::new(self.shared());
        world.dimensions.scale_by_size(world.size_y(), n)
    }
}
impl Map {
    fn coordinates(self) -> crate::map_func::Map {
        crate::map_func::Map::from_log_x(self.size_x.trailing_zeros())
    }
}
use crate::clear_map::{ClearGround, ClearTile};
use crate::direction_func::{diag_dir_to_axis, other_axis, reverse_diag_dir};
use crate::direction_type::DiagDirection;
use crate::landscape_type::LandscapeType;
use crate::random_func;
use crate::town::Town;
use crate::tree_map::{TreeGround, TreeGrowthStage, get_tree_ground, get_tree_growth};
/// `Industry::type`.
pub(crate) fn industry_type(i: *const Industry) -> IndustryType {
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    unsafe { (*i).r#type }
}
/// `GetIndustrySpec(i->type)` of a live industry.
pub(crate) fn spec_of(i: *mut Industry) -> *const IndustrySpec {
    get_industry_spec(industry_type(i))
}
/// `Industry::ctlflags`.
fn ctlflags(i: *const Industry) -> IndustryControlFlags {
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    unsafe { (*i).ctlflags }
}
fn observe(i: *mut Industry) -> Observation {
    let spec = spec_of(i);
    // SAFETY: The live spec of the industry's type; field-sized loads.
    unsafe {
        Observation {
            i,
            behaviour: IndustryBehaviours::from_base((*spec).behaviour),
            callbacks: IndustryCallbackMasks::from_base((*spec).callback_mask),
            life: IndustryLifeTypes::from_base((*spec).life_type),
            kind: industry_type(i),
            up_text: StringID::from_base((*spec).production_up_text),
            down_text: StringID::from_base((*spec).production_down_text),
            closure_text: StringID::from_base((*spec).closure_text),
        }
    }
}
/// `i->last_prod_year = year` of the live industry `i`.
pub(crate) fn set_last_prod_year(i: *mut Industry, year: crate::timer_game_economy::EconomyYear) {
    // SAFETY: The caller's live industry; one field-sized store.
    unsafe { (*i).last_prod_year = year };
}
fn produced(i: *mut Industry, slot: usize) -> *mut ProducedCargo {
    // SAFETY: A live industry under the game-state mutex, and `slot` is below the length, as the
    // original's subscript requires; the vector's borrow ends here.
    unsafe { (*i).produced.as_mut_ptr().add(slot) }
}
pub(crate) fn accepted(i: *mut Industry, slot: usize) -> *mut AcceptedCargo {
    // SAFETY: A live industry under the game-state mutex, and `slot` is below the length, as the
    // original's subscript requires; the vector's borrow ends here.
    unsafe { (*i).accepted.as_mut_ptr().add(slot) }
}
/// `i->produced[slot].cargo`.
#[expect(unsafe_code, reason = "a field-sized load of the live industry's slot")]
fn produced_cargo(i: *mut Industry, slot: usize) -> CargoType {
    // SAFETY: A live slot of a live industry, under the game-state mutex.
    unsafe { (*produced(i, slot)).cargo }
}
/// `i->accepted[slot].cargo`.
#[expect(unsafe_code, reason = "a field-sized load of the live industry's slot")]
fn accepted_cargo(i: *mut Industry, slot: usize) -> CargoType {
    // SAFETY: A live slot of a live industry, under the game-state mutex.
    unsafe { (*accepted(i, slot)).cargo }
}
fn produced_count(i: *mut Industry) -> usize {
    // SAFETY: A live industry under the game-state mutex; the vector's borrow ends here.
    unsafe { (*i).produced.len() }
}
pub(crate) fn accepted_count(i: *mut Industry) -> usize {
    // SAFETY: A live industry under the game-state mutex; the vector's borrow ends here.
    unsafe { (*i).accepted.len() }
}
/// `Industry::GetProduced`, including its invalid-cargo empty slot.
unsafe fn get_produced(i: *const Industry, slot: usize) -> *const ProducedCargo {
    static EMPTY: ProducedCargo = ProducedCargo::new(CargoType::INVALID_CARGO);
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    let produced = unsafe { &(*i).produced };
    produced.get(slot).map_or(&raw const EMPTY, ptr::from_ref)
}
/// `Industry::GetAccepted`. The shared empty slot is immutable, as in the header.
pub(crate) unsafe fn get_accepted(i: *const Industry, slot: usize) -> *const AcceptedCargo {
    struct Empty(AcceptedCargo);
    // SAFETY: immutable static, null history pointer; no mutation is exposed.
    unsafe impl Sync for Empty {}
    static EMPTY: Empty = Empty(AcceptedCargo::new(CargoType::INVALID_CARGO));
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    let accepted = unsafe { &(*i).accepted };
    accepted.get(slot).map_or(&raw const EMPTY.0, ptr::from_ref)
}

/// `Industry::GetCargoProduced`: invalid cargo never matches, then first slot wins.
pub(crate) unsafe fn get_cargo_produced(i: *const Industry, cargo: CargoType) -> Option<usize> {
    if !is_valid_cargo_type(cargo) {
        return None;
    }
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    unsafe { &(*i).produced }
        .iter()
        .position(|p| p.cargo == cargo)
}
/// `Industry::GetCargoAccepted`, with the same validity and ordering contract.
pub(crate) unsafe fn get_cargo_accepted(i: *const Industry, cargo: CargoType) -> Option<usize> {
    if !is_valid_cargo_type(cargo) {
        return None;
    }
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    unsafe { &(*i).accepted }
        .iter()
        .position(|a| a.cargo == cargo)
}
/// `Industry::exclusive_supplier`.
///
/// # Safety
/// Live serialized industry; observe after the refusal callback.
pub(crate) unsafe fn exclusive_supplier(i: *const Industry) -> Owner {
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    unsafe { (*i).exclusive_supplier }
}
/// The accepted-cargo bookkeeping of `DeliverGoodsToIndustry`: add up to the room left in
/// the slot, count it as accepted this month, and record the delivery date.
///
/// SAFETY: Live accepted slot selected by `GetCargoAccepted`; the date leaf cannot resize slots.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DeliverGoodsToIndustry keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn accept_delivery(
    i: *mut Industry,
    slot: usize,
    pieces: u32,
    date: impl FnOnce() -> crate::timer_game_economy::EconomyDate,
) -> u32 {
    let a = accepted(i, slot);
    let amount = pieces.min(u32::from(u16::MAX - unsafe { (*a).waiting }));
    // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
    unsafe {
        (*a).waiting = (*a).waiting.wrapping_add(amount as u16);
        let history = (*a).get_or_create_history();
        let count = &mut (*history)[usize::from(THIS_MONTH)].accepted;
        *count = count.wrapping_add(amount as u16);
    }
    let now = date();
    // SAFETY: A live slot of the industry under the game-state mutex; one field-sized store.
    unsafe { (*a).last_accepted = now };
    amount
}
impl ProducedHistory {
    /// `Industry::ProducedHistory::PctTransported`: percentage of cargo transported, as a
    /// fraction of 255.
    pub(crate) fn pct_transported(self) -> u8 {
        if self.production == 0 {
            return 0;
        }
        crate::math::clamp_to_u8(i64::from(
            u32::from(self.transported) * 256 / u32::from(self.production),
        ))
    }
}
/// Helper for `ProduceIndustryGoods` that scales and produces cargos.
/// `scale` tells whether to scale production of this cargo directly.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ProduceIndustryGoodsHelper keeps the original's implicit C++ integer conversions"
)]
fn produce_industry_goods_helper(i: *mut Industry, scale: bool) {
    for n in 0..produced_count(i) {
        let p = produced(i, n);
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            if !is_valid_cargo_type((*p).cargo) {
                continue;
            }
        }
        let mut amount = unsafe { u16::from((*p).rate) };
        if scale {
            amount = scale_by_cargo_scale(u32::from(amount), false) as u16;
        }
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            (*p).waiting =
                crate::math::clamp_to_u16(i64::from(u32::from((*p).waiting) + u32::from(amount)));
        }
    }
}
/// `ProduceIndustryGoods`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ProduceIndustryGoods keeps the original's implicit C++ integer conversions"
)]
fn produce_industry_goods(i: *mut Industry, svc: &Services) {
    let indsp = spec_of(i);
    // play a sound?
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    if gb(u32::from(unsafe { (*i).counter }), 0, 6) == 0 {
        let r = random_func::random();
        if chance16_i(1, 14, r) {
            let sounds = unsafe { (*indsp).random_sounds.len() } as u16;
            if sounds != 0
                && settings_client().sound.ambient.get()
                // SAFETY: A live industry under the game-state mutex; field-sized loads of its slots.
        && (0..produced_count(i)).any(|slot| unsafe {
                    (*produced(i, slot)).history[usize::from(LAST_MONTH)].production > 0
                })
            {
                // Play sound since last month had production
                let index = (((r >> 16) * u32::from(sounds)) >> 16) as usize;
                let sound = SoundFx::from_underlying(unsafe { (&(*indsp).random_sounds)[index] });
                // SAFETY: A live industry under the game-state mutex; one field-sized load.
                let tile = unsafe { (*i).location.tile };
                snd_play_tile_fx(svc.shared(), sound.into(), tile);
            }
        }
    }
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).counter = (*i).counter.wrapping_sub(1);
    }
    let callbacks = callback_mask(indsp);
    let callback = callbacks.test(IndustryCallbackMask::Production256Ticks);
    // If using an industry callback, scale the callback interval by cargo scale percentage.
    if callback
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        && unsafe {
            u32::from((*i).counter)
                % crate::economy_func::scale_by_inverse_cargo_scale(
                    INDUSTRY_PRODUCE_TICKS.cast_unsigned(),
                    false,
                )
                == 0
        }
    {
        industry_production_callback(i, 1, svc);
        produce_industry_goods_helper(i, false);
    }
    // All other production and special effects happen every 256 ticks, and cargo
    // production is just scaled by the cargo scale percentage. This keeps a slow trickle of
    // production to avoid confusion at low scale factors when the industry seems to be
    // doing nothing for a long period of time.
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    if unsafe { i32::from((*i).counter) % INDUSTRY_PRODUCE_TICKS != 0 } {
        return;
    }
    // Handle non-callback cargo production.
    if !callback {
        produce_industry_goods_helper(i, true);
    }
    let indbehav = behaviour(spec_of(i));
    // The two special effects share one shape: CBID_INDUSTRY_SPECIAL_EFFECT with parameter
    // 0 for planting fields and 1 for cutting trees.
    for (flag, parameter) in [
        (IndustryBehaviour::PlantFields, 0),
        (IndustryBehaviour::CutTrees, 1),
    ] {
        if !indbehav.test(flag) {
            continue;
        }
        let cb_res = if callbacks.test(IndustryCallbackMask::SpecialEffect) {
            let random = random_func::random();
            resolver::get_industry_callback(
                svc.resolver(),
                &resolver::IndustriesResolverArgs {
                    callback: CallbackID::CBID_INDUSTRY_SPECIAL_EFFECT,
                    callback_param1: random,
                    callback_param2: parameter,
                    ..resolver::IndustriesResolverArgs::new(
                        // SAFETY: A live industry under the game-state mutex; the callee keeps
                        // no reference to it.
                        unsafe { location_tile(i) },
                        i,
                        industry_type(i),
                    )
                },
                RegisterSpan::EMPTY,
            )
        } else {
            CALLBACK_FAILED
        };
        let act = if cb_res != CALLBACK_FAILED {
            // SAFETY: The spec's file is live, and the original dereferences it untested.
            let file = unsafe {
                GRFFileRef::of(svc.shared(), (*spec_of(i)).grf_prop.props.grffile.cast())
            };
            convert_boolean_callback(file, CallbackID::CBID_INDUSTRY_SPECIAL_EFFECT, cb_res)
        } else if parameter == 0 {
            random_func::chance16(1, 8)
        } else {
            // SAFETY: A live industry under the game-state mutex; one field-sized load.
            unsafe { i32::from((*i).counter) % INDUSTRY_CUT_TREE_TICKS == 0 }
        };
        if act {
            let (id, map) = (industry_index(i), tick_map(svc));
            if parameter == 0 {
                plant_random_farm_field_with_settings(i, id, map, svc);
            } else {
                chop_lumber_mill_trees(i, id, map, svc);
            }
        }
    }
    // TriggerIndustryRandomisation and TriggerIndustryAnimation for IndustryTick.
    trigger_industry_tick(i, svc);
}
/// `TriggerIndustryRandomisation` then `TriggerIndustryAnimation` for `IndustryTick`.
fn trigger_industry_tick(i: *mut Industry, svc: &Services) {
    let size_x = svc.shared().map().size_x();
    // SAFETY: The caller's live industry.
    unsafe {
        trigger_industry_randomisation(i, IndustryRandomTrigger::IndustryTick, size_x, svc);
        trigger_industry_animation(i, IndustryAnimationTrigger::IndustryTick, size_x, svc);
    }
}
/// `OnTick_Industry`.
///
/// # Safety
/// Live synchronous services; C++ supplies serial world
/// access and terminating noexcept environmental failures. No borrowed
/// reference survives a service, including recursive production on construction.
pub(crate) unsafe fn on_tick_industry(services: *const Services) {
    let s = unsafe { &*services };
    let b = build_fields();
    unsafe {
        if (*b).sound_ctr != 0 {
            (*b).sound_ctr = (*b).sound_ctr.wrapping_add(1);
            if (*b).sound_ctr == 75 {
                if settings_client().sound.ambient.get() {
                    let tile = TileIndex::from_base((*b).sound_tile);
                    snd_play_tile_fx(s.shared(), SoundFx::SND_37_LUMBER_MILL_2.into(), tile);
                }
            } else if (*b).sound_ctr == 160 {
                (*b).sound_ctr = 0;
                if settings_client().sound.ambient.get() {
                    let tile = TileIndex::from_base((*b).sound_tile);
                    snd_play_tile_fx(s.shared(), SoundFx::SND_36_LUMBER_MILL_3.into(), tile);
                }
            }
        }
    }
    if crate::session::game_mode() == crate::openttd::GameMode::GM_EDITOR {
        return;
    }
    for i in INDUSTRY_POOL.iter() {
        produce_industry_goods(i, s);
        let index = u64::from(industry_index(i).base());
        if tick_counter().wrapping_add(index) % DAY_TICKS as u64 == 0 {
            for n in 0..accepted_count(i) {
                let a = accepted(i, n);
                unsafe {
                    (*a).accumulated_waiting = (*a)
                        .accumulated_waiting
                        .wrapping_add(u32::from((*a).waiting));
                }
            }
        }
    }
}
/// `TransportIndustryGoods`: move the waiting produced cargo of an industry to its
/// stations; whether any cargo moved.
/// # Safety
/// Industry and services follow the tick contract; distribution can reenter
/// industry access, so history/waiting writes occur before/after with raw fields.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TransportIndustryGoods keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn transport_industry_goods(i: *mut Industry, s: &Services) -> bool {
    // SAFETY: The spec table lives for the process; one field-sized read.
    let minimal_cargo = unsafe { (*spec_of(i)).minimal_cargo };
    let recession = crate::economy_func::economy_is_in_recession();
    let mut moved_cargo = false;
    let mut catchment = None;
    for n in 0..produced_count(i) {
        let p = produced(i, n);
        // SAFETY: A live slot of a live industry, under the game-state mutex; one field-sized
        // load.
        let mut cw = unsafe { u32::from(crate::math::clamp_to_u8(i64::from((*p).waiting))) };
        // SAFETY: A live slot of a live industry, under the game-state mutex; one field-sized
        // load.
        if cw <= u32::from(minimal_cargo) || unsafe { !is_valid_cargo_type((*p).cargo) } {
            continue;
        }
        unsafe {
            (*p).waiting = (*p).waiting.wrapping_sub(cw as u16);
        }
        // fluctuating economy?
        if recession {
            cw = cw.div_ceil(2);
        }
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            (*p).history[usize::from(THIS_MONTH)].production = (*p).history
                [usize::from(THIS_MONTH)]
            .production
            .wrapping_add(cw as u16);
        }
        let c = catchment.get_or_insert_with(|| crate::station::Ctx::from_shared(s.shared()));
        let source = crate::source_type::Source::industry(industry_index(i));
        // SAFETY: A live industry; the station set is re-read between observations.
        let am = unsafe {
            crate::station::move_goods_to_station(
                (*p).cargo,
                cw,
                source,
                stations_near(i),
                (*i).exclusive_consumer,
                c,
            )
        };
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            (*p).history[usize::from(THIS_MONTH)].transported = (*p).history
                [usize::from(THIS_MONTH)]
            .transported
            .wrapping_add(am as u16);
        }
        moved_cargo |= am != 0;
    }
    moved_cargo
}
/// `Industry::RecomputeProductionMultipliers`: recompute `production_rate` for the current
/// `prod_level`. This function is only valid when not using smooth economy.
fn recompute_production_multipliers(i: *mut Industry, svc: &Services) {
    let indspec = spec_of(i);
    native_assert!(svc.assertions() => uses_original_economy(
        crate::newgrf_callbacks::IndustryCallbackMasks::from_base(unsafe {
            (*indspec).callback_mask
        }),
        settings_game().economy.r#type.get(),
    ));
    recompute_production_rates(i);
}
/// The body of `Industry::RecomputeProductionMultipliers` after its assertion, which
/// the native method evaluates before calling the export below.
#[allow(
    clippy::cast_possible_truncation,
    reason = "Industry::RecomputeProductionMultipliers keeps the original's implicit C++ integer conversions"
)]
fn recompute_production_rates(i: *mut Industry) {
    // Rates are rounded up, so e.g. oilrig always produces some passengers
    for n in 0..produced_count(i) {
        let indspec = spec_of(i);
        let rate = u32::from(unsafe { (*indspec).production_rate[n] });
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        let value = rate * unsafe { u32::from((*i).prod_level) };
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            (*produced(i, n)).rate =
                crate::math::clamp_to_u8(i64::from(value.div_ceil(u32::from(PRODLEVEL_DEFAULT))));
        }
    }
}
/// # Safety
/// Live industry; the original `UsesOriginalEconomy` precondition applies.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_recompute(i: *mut Industry) {
    recompute_production_rates(i);
}
/// `UpdateIndustryStatistics`.
fn update_industry_statistics(i: *mut Industry) {
    let month = u32::from(crate::timer_game_common::economy_month());
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        (*i).valid_history = update_valid_history((*i).valid_history, &HISTORY_YEAR, month);
    }
    for n in 0..produced_count(i) {
        let p = produced(i, n);
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            if !is_valid_cargo_type((*p).cargo) {
                continue;
            }
            if (*p).history[usize::from(THIS_MONTH)].production != 0 {
                set_last_prod_year(i, crate::timer_game_common::economy_year());
            }
            rotate_history(&mut (*p).history, (*i).valid_history, &HISTORY_YEAR, month);
        }
    }
    for n in 0..accepted_count(i) {
        let a = accepted(i, n);
        // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
        unsafe {
            if !is_valid_cargo_type((*a).cargo) || (*a).history.is_null() {
                continue;
            }
            let history = (*a).history;
            (*history)[usize::from(THIS_MONTH)].waiting =
                get_and_reset_accumulated_average(&mut (*a).accumulated_waiting);
            rotate_history(&mut *history, (*i).valid_history, &HISTORY_YEAR, month);
        }
    }
}
/// Protects an industry from closure if the appropriate flags and conditions are met.
/// `CanCloseLastInstance` must be set (which, by default, it is not) and the count of
/// industries of this type must one (or lower) in order to be protected against closure.
/// Returns true if protection is on, false otherwise (except for oil wells).
fn check_industry_close_down_protection(o: Observation) -> bool {
    // oil wells (or the industries with that flag set) are always allowed to closedown
    if o.behaviour.test(IndustryBehaviour::DontIncrProd)
        && settings_game().game_creation.landscape.get() == LandscapeType::Temperate
    {
        return false;
    }
    !o.behaviour.test(IndustryBehaviour::CanCloseLastInstance)
        && get_industry_type_count(o.kind) <= 1
}
const PERCENT_TRANSPORTED_60: u32 = 153;
const PERCENT_TRANSPORTED_80: u32 = 204;

/// Change industry production or do closure. `monthly` is true for the monthly call and
/// false for the random call.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "ChangeIndustryProduction keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "ChangeIndustryProduction is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
fn change_industry_production(i: *mut Industry, svc: &Services, monthly: bool) {
    let obs = observe(i);
    let mut str = STR_NULL;
    let mut closeit = false;
    let mut standard = false;
    let mut suppress_message = false;
    // reinitialize production_rate to match prod_level
    let mut recalculate_multipliers = false;
    // use original economy for industries using production related callbacks
    let original_economy =
        uses_original_economy(obs.callbacks, settings_game().economy.r#type.get());
    let mut div = 0u8;
    let mut mul = 0u8;
    let mut increment = 0i8;
    let callback_enabled = obs.callbacks.test(if monthly {
        IndustryCallbackMask::MonthlyProdChange
    } else {
        IndustryCallbackMask::ProductionChange
    });
    if callback_enabled {
        let random = random_func::random();
        let mut reg = [0i32; 1];
        let result = resolver::get_industry_callback(
            svc.resolver(),
            &resolver::IndustriesResolverArgs {
                callback: if monthly {
                    CallbackID::CBID_INDUSTRY_MONTHLYPROD_CHANGE
                } else {
                    CallbackID::CBID_INDUSTRY_PRODUCTION_CHANGE
                },
                callback_param2: random,
                ..resolver::IndustriesResolverArgs::new(
                    // SAFETY: A live industry under the game-state mutex; the callee keeps no
                    // reference to it.
                    unsafe { location_tile(i) },
                    i,
                    industry_type(i),
                )
            },
            RegisterSpan::from(&mut reg[..]),
        );
        let mut res = u32::from(result);
        // failed callback means "do nothing"
        if res != u32::from(CALLBACK_FAILED) {
            suppress_message = has_bit(res, 7);
            // Get the custom message if any
            if has_bit(res, 8) {
                // SAFETY: The live spec of the industry's type; one field-sized load.
                let grfid = unsafe { (*spec_of(i)).grf_prop.props.grfid };
                str = crate::newgrf_stringmapping::map_grf_string_id(
                    grfid,
                    crate::newgrf_text_type::GRFStringID::from_base(gb(reg[0] as u32, 0, 16)),
                );
            }
            res = gb(res, 0, 4);
            match res {
                // Do nothing, but show the custom message if any
                0x0 => {}
                // Halve industry production. If production reaches the quarter of the
                // default, the industry is closed instead.
                0x1 => div = 1,
                // Double industry production if it hasn't reached eight times of the
                // original yet.
                0x2 => mul = 1,
                // The industry announces imminent closure, and is physically removed from
                // the map next month.
                0x3 => closeit = true,
                // Do the standard random production change as if this industry was a
                // primary one.
                0x4 => standard = true,
                // Divide production by 4, 8, 16, or 32 for 0x8
                0x5..=0x8 => div = (res - 0x3) as u8,
                // Multiply production by 4, 8, 16, or 32 for 0xC
                0x9..=0xC => mul = (res - 0x7) as u8,
                // decrement production; increment production
                0xD | 0xE => increment = if res == 0x0D { -1 } else { 1 },
                // Set production to third byte of register 0x100
                0xF => {
                    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
                    unsafe {
                        (*i).prod_level = crate::math::clamp(
                            gb(reg[0] as u32, 16, 8) as i32,
                            i32::from(PRODLEVEL_MINIMUM),
                            i32::from(PRODLEVEL_MAXIMUM),
                        ) as u8;
                    }
                    recalculate_multipliers = true;
                }
                _ => crate::services_assert::not_reached(),
            }
        }
    } else if monthly == original_economy
        || (!original_economy && settings_game().economy.r#type.get() == EconomyType::ET_FROZEN)
        || obs.life == INDUSTRYLIFE_BLACK_HOLE
    {
        return;
    }
    if standard
        || (!callback_enabled
            && obs.life.any(
                IndustryLifeTypes::from_element(IndustryLifeType::Organic).with(
                    IndustryLifeTypes::from_element(IndustryLifeType::Extractive),
                ),
            ))
    {
        // decrease or increase
        let only_decrease = obs.behaviour.test(IndustryBehaviour::DontIncrProd)
            && settings_game().game_creation.landscape.get() == LandscapeType::Temperate;
        if original_economy {
            if only_decrease || random_func::chance16(1, 3) {
                // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
                let pct = u32::from(unsafe {
                    (*get_produced(obs.i, 0)).history[usize::from(LAST_MONTH)].pct_transported()
                });
                // If more than 60% transported, 66% chance of increase, else 33% chance of
                // increase
                if !only_decrease && (pct > PERCENT_TRANSPORTED_60) != random_func::chance16(1, 3) {
                    // Increase production
                    mul = 1;
                } else {
                    // Decrease production
                    div = 1;
                }
            }
        } else if settings_game().economy.r#type.get() == EconomyType::ET_SMOOTH {
            closeit = !ctlflags(i).any(
                IndustryControlFlags::from_element(IndustryControlFlag::NoClosure).with(
                    IndustryControlFlags::from_element(IndustryControlFlag::NoProductionDecrease),
                ),
            );
            for slot in 0..produced_count(obs.i) {
                let p = produced(obs.i, slot);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if unsafe { !is_valid_cargo_type((*p).cargo) } {
                    continue;
                }
                let r = random_func::random();
                let pct =
                    u32::from(unsafe { (*p).history[usize::from(LAST_MONTH)] }.pct_transported());
                // If over 60% is transported, mult is 1, else mult is -1.
                let mut mult = if pct > PERCENT_TRANSPORTED_60 { 1 } else { -1 };
                let old_prod = unsafe { i32::from((*p).rate) };
                let mut new_prod = old_prod;
                // For industries with only_decrease flags (temperate terrain Oil Wells),
                // the multiplier will always be -1 so they will only decrease.
                if only_decrease {
                    mult = -1;
                // For normal industries, if over 60% is transported, 33% chance for decrease.
                // Bonus for very high station ratings (over 80%): 16% chance for decrease.
                } else if chance16_i(1, if pct > PERCENT_TRANSPORTED_80 { 6 } else { 3 }, r) {
                    mult *= -1;
                }
                // 4.5% chance for 3-23% (or 1 unit for very low productions) production
                // change, determined by mult value. If mult = 1 prod. increases, else (-1) it
                // decreases.
                if chance16_i(1, 22, r >> 16) {
                    new_prod = new_prod.wrapping_add(
                        mult * (((random_func::random_range(50) + 10) * old_prod as u32) >> 8)
                            .max(1) as i32,
                    );
                }
                // Prevent production to overflow or Oil Rig passengers to be over-"produced"
                new_prod = crate::math::clamp(new_prod, 1, 255);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if unsafe { (*p).cargo }
                    == crate::cargo_registry::get_cargo_type_by_label(
                        crate::cargo_type::CargoLabel::CT_PASSENGERS,
                    )
                    && !obs.behaviour.test(IndustryBehaviour::NoPaxProdClamp)
                {
                    new_prod = crate::math::clamp(new_prod, 0, 16);
                }
                // If override flags are set, prevent actually changing production if any was
                // decided on
                if (ctlflags(i).test(IndustryControlFlag::NoProductionDecrease)
                    && new_prod < old_prod)
                    || (ctlflags(i).test(IndustryControlFlag::NoProductionIncrease)
                        && new_prod > old_prod)
                {
                    continue;
                }
                // Do not stop closing the industry when it has the lowest possible production
                // rate
                if new_prod == old_prod && old_prod > 1 {
                    closeit = false;
                    continue;
                }
                let percent = if old_prod == 0 {
                    100
                } else {
                    new_prod * 100 / old_prod - 100
                };
                unsafe {
                    (*p).rate = new_prod as u8;
                }
                // Close the industry when it has the lowest possible production rate
                if new_prod > 1 {
                    closeit = false;
                }
                if percent.abs() >= 10 {
                    report_news_production_change_industry(
                        obs.i,
                        // SAFETY: A live slot of a live industry, under the game-state mutex;
                        // one field-sized load.
                        unsafe { (*p).cargo },
                        percent,
                        svc,
                    );
                }
            }
        }
    }
    // If override flags are set, prevent actually changing production if any was decided on
    if (ctlflags(i).test(IndustryControlFlag::NoProductionDecrease) && (div > 0 || increment < 0))
        || (ctlflags(i).test(IndustryControlFlag::NoProductionIncrease)
            && (mul > 0 || increment > 0))
    {
        return;
    }
    if ctlflags(i).test(IndustryControlFlag::ExternalProdLevel) {
        div = 0;
        mul = 0;
        increment = 0;
    }
    if !callback_enabled
        && obs.life.test(IndustryLifeType::Processing)
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        && unsafe {
            crate::timer_game_common::economy_year() - (*i).last_prod_year
                >= PROCESSING_INDUSTRY_ABANDONMENT_YEARS
        }
        && random_func::chance16(1, if original_economy { 2 } else { 180 })
    {
        closeit = true;
    }
    // Increase if needed
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    while mul != 0 && unsafe { (*i).prod_level < PRODLEVEL_MAXIMUM } {
        mul = mul.wrapping_sub(1);
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            (*i).prod_level =
                (u16::from((*i).prod_level) * 2).min(u16::from(PRODLEVEL_MAXIMUM)) as u8;
        }
        recalculate_multipliers = true;
        if str == STR_NULL {
            str = obs.up_text;
        }
    }
    // Decrease if needed
    while div != 0 && !closeit {
        div = div.wrapping_sub(1);
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        if unsafe { (*i).prod_level == PRODLEVEL_MINIMUM } {
            closeit = true;
            break;
        }
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            (*i).prod_level = ((*i).prod_level / 2).max(PRODLEVEL_MINIMUM);
        }
        recalculate_multipliers = true;
        if str == STR_NULL {
            str = obs.down_text;
        }
    }
    // Increase or Decreasing the production level if needed
    if increment != 0 {
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        if increment < 0 && unsafe { (*i).prod_level == PRODLEVEL_MINIMUM } {
            closeit = true;
        } else {
            // SAFETY: A live industry under the game-state mutex; no reference spans a call.
            unsafe {
                (*i).prod_level = crate::math::clamp_u(
                    (i32::from((*i).prod_level) + i32::from(increment)) as u32,
                    u32::from(PRODLEVEL_MINIMUM),
                    u32::from(PRODLEVEL_MAXIMUM),
                ) as u8;
            }
            recalculate_multipliers = true;
        }
    }
    // Recalculate production_rate
    // For non-smooth economy these should always be synchronized with prod_level
    if recalculate_multipliers {
        recompute_production_multipliers(obs.i, svc);
    }
    // Close if needed and allowed
    if closeit
        && !check_industry_close_down_protection(obs)
        && !ctlflags(i).test(IndustryControlFlag::NoClosure)
    {
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            (*i).prod_level = PRODLEVEL_CLOSURE;
        }
        set_window_dirty(
            WindowClass::WC_INDUSTRY_VIEW,
            WindowNumber::from(industry_index(i)),
        );
        str = obs.closure_text;
    }
    if !suppress_message && str != STR_NULL {
        change_industry_production_news(obs.i, str, closeit, svc);
    }
}
/// The tail of `ChangeIndustryProduction`: compute the news category, set the parameters of
/// the news string `str` and report the news to the user.
fn change_industry_production_news(i: *mut Industry, str: StringID, closeit: bool, svc: &Services) {
    let index = industry_index(i);
    /* Compute news category */
    let nt = if closeit {
        crate::ai::broadcast_new_event(&ScriptEvent::industry_close(index), CompanyID::Invalid);
        crate::game::new_event(&ScriptEvent::industry_close(index));
        NewsType::IndustryClose
    } else {
        servicing_news_type(servicing(i, svc))
    };
    /* Set parameters of news string */
    // SAFETY: The live spec of the industry's type; one field-sized load.
    let name = || Integer(u64::from(unsafe { (*spec_of(i)).name }));
    let town = || Integer(u64::from(town_index(i).base()));
    let headline = if str > STR_LAST_STRINGID {
        get_encoded_string(
            str,
            &[Integer(u64::from(STR_TOWN_NAME.base())), town(), name()],
        )
    } else if closeit {
        get_encoded_string(
            str,
            &[
                Integer(u64::from(STR_FORMAT_INDUSTRY_NAME.base())),
                town(),
                name(),
            ],
        )
    } else {
        get_encoded_string(str, &[Integer(u64::from(index.base()))])
    };
    /* and report the news to the user */
    if closeit {
        let tile = location(i).tile;
        let diff = svc.shared().map().diff(1, 1);
        add_tile_news_item(
            &headline,
            nt,
            tile + diff,
            crate::station_type::StationID::Invalid,
        );
    } else {
        add_industry_news_item(&headline, nt, index);
    }
}
/// The news category of `WhoCanServiceIndustry`'s result.
pub(super) fn servicing_news_type(servicing: Servicing) -> NewsType {
    match servicing {
        Servicing::Nobody => NewsType::IndustryNobody,
        Servicing::Other => NewsType::IndustryOther,
        Servicing::Company => NewsType::IndustryCompany,
    }
}
/// `i->index` of a live industry.
pub(crate) fn industry_index(i: *const Industry) -> IndustryID {
    // SAFETY: A live industry; one field-sized read.
    unsafe { (*i).index }
}
/// `i->town->index` of a live industry.
pub(crate) fn town_index(i: *const Industry) -> crate::town_type::TownID {
    // SAFETY: A live industry; one field-sized read.
    crate::town::index(unsafe { (*i).town })
}
/// Original `ReportNewsProductionChangeIndustry`: report news that industry production has
/// changed significantly. `percent` is the percentage of change (>0 means increase, <0 means
/// decrease).
fn report_news_production_change_industry(
    i: *mut Industry,
    cargo: CargoType,
    percent: i32,
    svc: &Services,
) {
    let nt = servicing_news_type(servicing(i, svc));
    let index = industry_index(i);
    add_industry_news_item(
        &get_encoded_string(
            if percent >= 0 {
                STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH
            } else {
                STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH
            },
            &[
                Integer(u64::from(
                    crate::cargotype::cargo_spec_get(cargo).name().base(),
                )),
                Integer(u64::from(index.base())),
                Integer(u64::from(percent.unsigned_abs())),
            ],
        ),
        nt,
        index,
    );
}
/// `IndustryTypeBuildData::GetIndustryTypeData`: set the `probability` and `min_number`
/// fields for the industry type `it` for a running game. Returns whether at least one of
/// the fields has changed value.
fn get_industry_type_data(f: *mut BuildFields, it: IndustryType, s: &Services) -> bool {
    let (probability, min_number) = get_industry_game_play_probability(it, s);
    let probability = u32::from(probability);
    unsafe {
        let changed = min_number != (*f).min_number || probability != (*f).probability;
        (*f).min_number = min_number;
        (*f).probability = probability;
        changed
    }
}
/// `GetIndustryGamePlayProbability`: the probability of `it` during gameplay, with its
/// `min_number`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetIndustryGamePlayProbability keeps the original's implicit C++ integer conversions"
)]
fn get_industry_game_play_probability(it: IndustryType, s: &Services) -> (u16, u8) {
    if settings_game().difficulty.industry_density.get()
        == crate::settings_type::IndustryDensity::ID_FUND_ONLY
    {
        return (0, 0);
    }
    let ind_spc = get_industry_spec(it);
    let climate = settings_game()
        .game_creation
        .landscape
        .get()
        .to_underlying();
    let (behaviour, enabled, layouts, chance) = unsafe {
        (
            IndustryBehaviours::from_base((*ind_spc).behaviour),
            (*ind_spc).enabled,
            !(*ind_spc).layouts.is_empty(),
            (*ind_spc).appear_ingame[usize::from(climate)],
        )
    };
    let year = crate::timer_game_common::calendar_year();
    if !enabled
        || !layouts
        || (behaviour.test(IndustryBehaviour::Before1950) && year > 1950)
        || (behaviour.test(IndustryBehaviour::After1960) && year < 1960)
    {
        return (0, 0);
    }
    let chance = resolver::get_industry_probability_callback(
        it,
        IndustryAvailabilityCallType::IACT_RANDOMCREATION,
        u32::from(chance),
        unsafe { &*s.resolver },
    ) as u8;
    if chance == 0 {
        return (0, 0);
    }
    (
        u16::from(chance),
        u8::from(behaviour.test(IndustryBehaviour::CanCloseLastInstance)),
    )
}
fn build_fields() -> *mut BuilderFields {
    // SAFETY: The process-lifetime builder; an address, with no reference formed.
    unsafe { &raw mut (*INDUSTRY_BUILDER.get()).fields }
}
/// `&_industry_builder.daily_counter`, which the economy chunk saves as
/// `industry_daily_change_counter`.
pub(crate) fn daily_counter() -> *mut u32 {
    unsafe { ptr::addr_of_mut!((*build_fields()).daily_counter) }
}
/// `&_industry_builder.wanted_inds`, which `IBLD` saves.
pub(crate) fn wanted_inds() -> *mut u32 {
    // SAFETY: The process-lifetime builder; an address, with no reference formed.
    unsafe { &raw mut (*build_fields()).wanted_inds }
}
/// `_industry_builder.builddata + it`, which `ITBL` saves.
pub(crate) fn industry_type_build_data(it: IndustryType) -> *mut BuildFields {
    builddata(build_fields(), it)
}
/// `IndustryTypeBuildData::Reset` of every entry.
pub(crate) fn reset_industry_type_build_data() {
    for it in industry_types() {
        // SAFETY: The builder's own entry, of which no borrow is held.
        unsafe { (*industry_type_build_data(it)).reset() };
    }
}
/// `IndustryBuildData::builddata[it]`.
fn builddata(b: *mut BuilderFields, it: IndustryType) -> *mut BuildFields {
    unsafe { ptr::addr_of_mut!((*b).builddata[usize::from(it.base())]) }
}
/// Every industry type, `0..NUM_INDUSTRYTYPES`.
fn industry_types() -> impl Iterator<Item = IndustryType> {
    (0..IndustryType::NUM_INDUSTRYTYPES.base()).map(IndustryType::from_base)
}
impl BuildFields {
    /// `IndustryTypeBuildData::Reset`: reset the entry.
    fn reset(&mut self) {
        self.probability = 0;
        self.min_number = 0;
        self.target_count = 0;
        self.max_wait = 1;
        self.wait_count = 0;
    }
}
/// `IndustryBuildData::Reset`: completely reset the industry build data.
pub(crate) fn industry_build_data_reset() {
    // SAFETY: The builder's own field, of which no borrow is held.
    unsafe { *wanted_inds() = total().wrapping_shl(16) };
    reset_industry_type_build_data();
}
/// lower 16 bits is a float fraction, 3.5 industries per decade, divided by 10 * 12 months.
const NEWINDS_PER_MONTH: u32 = 0x38000 / (10 * 12);
/// `IndustryBuildData::EconomyMonthlyLoop`: monthly update of industry build data.
fn industry_build_data_economy_monthly_loop(s: &Services) {
    // 'no industries' setting.
    if settings_game().difficulty.industry_density.get()
        == crate::settings_type::IndustryDensity::ID_FUND_ONLY
    {
        return;
    }
    let b = build_fields();
    // To prevent running out of unused industries for the player to connect,
    // add a fraction of new industries each month, but only if the manager can keep up.
    // At most 2 industries for small maps, and 100 at the biggest map (about 6 months
    // industry build attempts).
    let max_behind = 1 + s.scale_by_map_size(3).min(99);
    if total().wrapping_add(max_behind) >= unsafe { (*b).wanted_inds >> 16 } {
        let increment = s.scale_by_map_size(NEWINDS_PER_MONTH);
        unsafe {
            (*b).wanted_inds = (*b).wanted_inds.wrapping_add(increment);
        }
    }
}
/// `IndustryBuildData::SetupTargetCount`: decide how many industries of each type are needed.
fn setup_target_count(s: &Services) {
    let b = build_fields();
    let mut changed = false;
    // Number of industries planned in the industry build data.
    let mut num_planned = 0u32;
    for it in industry_types() {
        let f = builddata(b, it);
        changed |= get_industry_type_data(f, it, s);
        num_planned += unsafe { u32::from((*f).target_count) };
    }
    // Desired total number of industries.
    let mut total_amount = unsafe { (*b).wanted_inds >> 16 };
    changed |= num_planned != total_amount;
    // All industries are still the same, no need to re-randomize.
    if !changed {
        return;
    }
    // Initialize the target counts.
    // Number of industries that should always be available.
    let mut force_build = 0;
    // Sum of probabilities.
    let mut total_prob = 0u32;
    for it in industry_types() {
        let ibd = builddata(b, it);
        unsafe {
            force_build += u32::from((*ibd).min_number);
            (*ibd).target_count = u16::from((*ibd).min_number);
            total_prob = total_prob.wrapping_add((*ibd).probability);
        }
    }
    // No buildable industries.
    if total_prob == 0 {
        return;
    }
    // Subtract forced industries from the number of industries available for construction.
    total_amount = total_amount.saturating_sub(force_build);
    // Assign number of industries that should be aimed for, by using the probability as a
    // weight.
    while total_amount > 0 {
        let mut r = random_func::random_range(total_prob);
        let mut it = IndustryType::from_base(0);
        while r >= unsafe { (*builddata(b, it)).probability } {
            r -= unsafe { (*builddata(b, it)).probability };
            it = IndustryType::from_base(it.base() + 1);
            native_assert!(s.assertions() => it.base() < IndustryType::NUM_INDUSTRYTYPES.base());
        }
        native_assert!(s.assertions() => unsafe { (*builddata(b, it)).probability } > 0);
        unsafe {
            (*builddata(b, it)).target_count = (*builddata(b, it)).target_count.wrapping_add(1);
        }
        total_amount -= 1;
    }
}
/// `Industry::GetIndustryTypeCount`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetIndustryTypeCount's static_cast<uint16_t> of the registry size"
)]
pub(crate) fn get_industry_type_count(it: IndustryType) -> u16 {
    native_assert!(it.base() < IndustryType::NUM_INDUSTRYTYPES.base());
    industries_of_type_count(it) as u16
}
/// Try to place the industry in the game. Since there is no feedback why placement fails,
/// there is no other option than to try a few times before concluding it does not work.
/// `try_hard` tries very hard to find a place (used to place at least one industry per
/// type). Returns the created industry, or null if creation failed.
fn place_industry(
    kind: IndustryType,
    creation_type: IndustryAvailabilityCallType,
    try_hard: bool,
    s: &Services,
) -> *mut Industry {
    let world = crate::map_func::World::new(s.shared());
    for _ in 0..if try_hard { 10000 } else { 2000 } {
        // CreateNewIndustry(RandomTile(), type, creation_type)
        let tile = world
            .dimensions
            .random_tile_seed(world.size_y(), random_func::random());
        // SAFETY: `s` is live for the synchronous creation attempt.
        let ind =
            unsafe { transaction::create_new_industry_with_services(tile, kind, creation_type, s) };
        if !ind.is_null() {
            return ind;
        }
    }
    ptr::null_mut()
}
/// `IndustryBuildData::TryBuildNewIndustry`: try to create a random industry, during
/// gameplay.
#[allow(
    clippy::cast_sign_loss,
    reason = "IndustryBuildData::TryBuildNewIndustry keeps the original's implicit C++ integer conversions"
)]
fn try_build_new_industry(s: &Services) {
    setup_target_count(s);
    let b = build_fields();
    // Number of industries that need to be build.
    let mut missing = 0i32;
    // Number of industry types eligible for build.
    let mut count = 0;
    // Sum of probabilities.
    let mut total_prob = 0u32;
    // Industry type that should be forcibly build.
    let mut forced_build = IndustryType::NUM_INDUSTRYTYPES;
    for it in industry_types() {
        let f = builddata(b, it);
        let difference =
            unsafe { i32::from((*f).target_count) } - i32::from(get_industry_type_count(it));
        missing = missing.wrapping_add(difference);
        // This type may not be built now.
        if unsafe { (*f).wait_count > 0 } {
            continue;
        }
        if difference > 0 {
            if i32::from(get_industry_type_count(it)) == 0
                && unsafe { (*f).min_number > 0 }
                // An industry that should exist at least once, is not available. Force it,
                // trying the most needed one first.
                && (forced_build == IndustryType::NUM_INDUSTRYTYPES
                    || difference
                        > unsafe { i32::from((*builddata(b, forced_build)).target_count) }
                            - i32::from(get_industry_type_count(forced_build)))
            {
                forced_build = it;
            }
            total_prob = total_prob.wrapping_add(difference as u32);
            count += 1;
        }
    }
    // Skip creation of an industry.
    if economy_is_in_recession()
        || (forced_build == IndustryType::NUM_INDUSTRYTYPES && (missing <= 0 || total_prob == 0))
    {
        count = 0;
    }
    if count >= 1 {
        // If not forced, pick a weighted random industry to build.
        // For the case that count == 1, there is no need to draw a random number.
        let it = if forced_build == IndustryType::NUM_INDUSTRYTYPES {
            // Non-forced, select an industry type to build (weighted random).
            let mut r = if count > 1 {
                random_func::random_range(total_prob)
            } else {
                0
            };
            let mut it = IndustryType::from_base(0);
            while it.base() < IndustryType::NUM_INDUSTRYTYPES.base() {
                let f = builddata(b, it);
                // Type may not be built now.
                if unsafe { (*f).wait_count == 0 } {
                    let difference = unsafe { i32::from((*f).target_count) }
                        - i32::from(get_industry_type_count(it));
                    // Too many of this kind.
                    if difference > 0 {
                        if count == 1 || r < difference as u32 {
                            break;
                        }
                        r -= difference as u32;
                    }
                }
                it = IndustryType::from_base(it.base() + 1);
            }
            native_assert!(s.assertions() => it.base() < IndustryType::NUM_INDUSTRYTYPES.base()
                    && unsafe { (*builddata(b, it)).target_count }
                        > get_industry_type_count(it));
            it
        } else {
            forced_build
        };
        // Try to create the industry.
        let ind = place_industry(
            it,
            IndustryAvailabilityCallType::IACT_RANDOMCREATION,
            false,
            s,
        );
        let f = builddata(b, it);
        if ind.is_null() {
            unsafe {
                // Compensate for decrementing below.
                (*f).wait_count = (*f).max_wait.wrapping_add(1);
                (*f).max_wait = (u32::from((*f).max_wait) + 2).min(1000) as u16;
            }
        } else {
            advertise(ind);
            unsafe {
                // Reduce waiting time of the industry type.
                (*f).max_wait = ((*f).max_wait / 2).max(1);
            }
        }
    }
    // Decrement wait counters.
    for it in industry_types() {
        let f = builddata(b, it);
        unsafe {
            if (*f).wait_count > 0 {
                (*f).wait_count -= 1;
            }
        }
    }
}
/// Every economy day handler for the industry changes (`_economy_industries_daily`).
/// Taking the original map size of 256*256, the number of random changes was always of just
/// one unit. But it cannot be the same on smaller or bigger maps. That number has to be
/// scaled up or down. For small maps, it implies that less than one change per month is
/// required, while on bigger maps, it would be way more. The daily loop handles those
/// changes.
///
/// # Safety
/// Original ordered daily timer invocation. The company services
/// temporarily change and restore the original current company.
pub(crate) unsafe fn economy_industries_daily(services: *const Services) {
    let s = unsafe { &*services };
    let b = build_fields();
    unsafe {
        (*b).daily_counter = (*b).daily_counter.wrapping_add((*b).daily_increment);
    }
    // Bits 16-31 of industry_construction_counter contain the number of industries to
    // change/create today, the lower 16 bit are a fractional part that might accumulate
    // over several days until it is sufficient for an industry.
    let change_loop = unsafe { ((*b).daily_counter >> 16) as u16 };
    // Reset the active part of the counter, just keeping the "fractional part"
    unsafe {
        (*b).daily_counter &= 0xFFFF;
    }
    // Nothing to do? get out
    if change_loop == 0 {
        return;
    }
    let cur_company = current_company();
    set_current_company(CompanyID::OWNER_NONE);
    // perform the required industry changes for the day
    // Between 3% and 9% chance of creating a new industry.
    let mut perc = 3;
    let wanted = unsafe { (*b).wanted_inds >> 16 };
    if wanted > total() {
        perc = (perc + wanted - total()).min(9);
    }
    for _ in 0..change_loop {
        if random_func::chance16(perc, 100) {
            try_build_new_industry(s);
        } else if let Some(i) = random_industry() {
            change_industry_production(i, s, false);
            set_window_dirty(
                WindowClass::WC_INDUSTRY_VIEW,
                WindowNumber::from(industry_index(i)),
            );
        }
    }
    set_current_company(cur_company);
    // production-change
    invalidate_window_data(
        WindowClass::WC_INDUSTRY_DIRECTORY,
        WindowNumber::from_base(0),
        i32::from(IndustryDirectoryInvalidateWindowData::IDIWD_PRODUCTION_CHANGE.to_underlying()),
        false,
    );
}
/// Every economy month handler for the industries (`_economy_industries_monthly`).
///
/// # Safety
/// Original ordered monthly invocation. Destruction happens only
/// after statistics and with all Rust borrows of the industry ended; next ID matches pool order.
pub(crate) unsafe fn economy_industries_monthly(services: *const Services) {
    let s = unsafe { &*services };
    let cur_company = current_company();
    set_current_company(CompanyID::OWNER_NONE);
    industry_build_data_economy_monthly_loop(s);
    for i in INDUSTRY_POOL.iter() {
        update_industry_statistics(i);
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        if unsafe { (*i).prod_level == PRODLEVEL_CLOSURE } {
            // SAFETY: The visited industry, which the walk does not read again.
            unsafe { delete_industry(i, s) };
        } else {
            change_industry_production(i, s, true);
            set_window_dirty(
                WindowClass::WC_INDUSTRY_VIEW,
                WindowNumber::from(industry_index(i)),
            );
        }
    }
    set_current_company(cur_company);
    // production-change
    invalidate_window_data(
        WindowClass::WC_INDUSTRY_DIRECTORY,
        WindowNumber::from_base(0),
        i32::from(IndustryDirectoryInvalidateWindowData::IDIWD_PRODUCTION_CHANGE.to_underlying()),
        false,
    );
}
/// `TrimIndustryAcceptedProduced`.
///
/// # Safety
/// Live industry with no outstanding iterators. Rust owns removal/history freeing.
pub(crate) unsafe fn trim_industry_accepted_produced(i: *mut Industry) {
    // SAFETY: A live industry under the game-state mutex; the slot borrows end here.
    unsafe {
        let a = &mut (*i).accepted;
        let n = a
            .iter()
            .rposition(|a| is_valid_cargo_type(a.cargo))
            .map_or(0, |n| n + 1);
        a.edit(|a| a.truncate(n));
        a.shrink_to_fit();
        let p = &mut (*i).produced;
        let n = p
            .iter()
            .rposition(|p| is_valid_cargo_type(p.cargo))
            .map_or(0, |n| n + 1);
        p.edit(|p| p.truncate(n));
        p.shrink_to_fit();
    }
}

/// `IsSuitableForFarmField`.
fn is_suitable_for_farm_field(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    allow_fields: bool,
    allow_rough: bool,
) -> bool {
    match world.kind(tile) {
        TileType::MP_CLEAR => {
            let clear = ClearTile::new(world, tile);
            if clear.is_snow_tile() {
                return false;
            }
            match clear.get_clear_ground() {
                ClearGround::CLEAR_DESERT => false,
                ClearGround::CLEAR_ROUGH => allow_rough,
                ClearGround::CLEAR_FIELDS => allow_fields,
                _ => true,
            }
        }
        TileType::MP_TREES => {
            let ground = world.asserted(move |m| get_tree_ground(m, tile));
            ground != TreeGround::TREE_GROUND_SHORE
                && (allow_rough || ground != TreeGround::TREE_GROUND_ROUGH)
        }
        _ => false,
    }
}
/// `IsTileType(tile, MP_CLEAR) && IsClearGround(tile, CLEAR_FIELDS)`.
fn is_field(world: &crate::map_func::World<'_>, tile: TileIndex) -> bool {
    world.is_tile_type(tile, TileType::MP_CLEAR)
        && ClearTile::new(world, tile).is_clear_ground(ClearGround::CLEAR_FIELDS)
}
/// Build farm field fence. `tile` is the tile to position the fence on, `size` the size of
/// the field being planted in tiles, `kind` the type of fence to set and `side` the side of
/// the tile to attempt placement.
#[allow(
    clippy::similar_names,
    reason = "SetupFarmFieldFence keeps the original's local variable names"
)]
fn setup_farm_field_fence(
    mut tile: TileIndex,
    mut size: u32,
    kind: u8,
    side: DiagDirection,
    map: Map,
    s: &Services,
) {
    let world = crate::map_func::World::new(s.shared());
    let diff = map
        .coordinates()
        .offs_by_axis(other_axis(diag_dir_to_axis(side)));
    let neighbour_diff = world.dimensions.tile_offs_by_diag_dir(side);
    loop {
        tile = map.coordinates().wrap_to_map(tile, map.size_y);
        if is_field(&world, tile) {
            let neighbour = tile + neighbour_diff;
            if !is_field(&world, neighbour)
                || ClearTile::new(&world, neighbour)
                    .field()
                    .get_fence(reverse_diag_dir(side))
                    == 0
            {
                // Add fence as long as neighbouring tile does not already have a fence in the
                // same position.
                let mut or = kind;
                if or == 1 && random_func::chance16(1, 7) {
                    or = 2;
                }
                world.set_fence(tile, side, u32::from(or));
            }
        }
        tile += diff;
        size -= 1;
        if size == 0 {
            break;
        }
    }
}
/// `_plantfarmfield_type`.
const PLANTFARMFIELD_TYPE: [u8; 16] = [1, 1, 1, 1, 1, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6];
/// `PlantFarmField`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "PlantFarmField keeps the original's implicit C++ integer conversions"
)]
fn plant_farm_field(
    tile: TileIndex,
    industry: IndustryID,
    map: Map,
    svc: &Services,
    landscape: &impl Fn() -> LandscapeType,
) {
    let world = crate::map_func::World::new(svc.shared());
    if landscape() == LandscapeType::Arctic
        && world.tile_z(tile) + 2 >= i32::from(crate::snow_line::get_snow_line())
    {
        return;
    }
    // determine field size
    let mut r = (random_func::random() & 0x303) + 0x404;
    if landscape() == LandscapeType::Arctic {
        r += 0x404;
    }
    let size_x = gb(r, 0, 8);
    let size_y = gb(r, 8, 8);
    let tiles = map.coordinates();
    let (tile_x, tile_y) = (tiles.tile_x(tile), tiles.tile_y(tile));
    let mut ta = TileArea::new(
        tiles.tile_xy(
            tile_x - tile_x.min(size_x / 2),
            tile_y - tile_y.min(size_y / 2),
        ),
        size_x as u16,
        size_y as u16,
    );
    ta.clamp_to_map(tiles, map.size_x.wrapping_mul(map.size_y));
    if ta.w == 0 || ta.h == 0 {
        return;
    }
    // check the amount of bad tiles
    let mut count = 0;
    for cur_tile in ta.tiles(tiles) {
        native_assert!(world.assertions() => cur_tile < svc.shared().map_size());
        count += u32::from(is_suitable_for_farm_field(&world, cur_tile, false, false));
    }
    if count * 2 < u32::from(ta.w) * u32::from(ta.h) {
        return;
    }
    // determine type of field
    r = random_func::random();
    let counter = gb(r, 5, 3);
    let field_type = (gb(r, 8, 8) * 9) >> 8;
    // make field
    for cur_tile in ta.tiles(tiles) {
        if is_suitable_for_farm_field(&world, cur_tile, true, true) {
            world.make_field(cur_tile, field_type, industry);
            world.set_clear_counter(cur_tile, counter);
            mark_tile_dirty_by_tile(svc.shared(), cur_tile);
        }
    }
    let mut kind = 3;
    if landscape() != LandscapeType::Arctic && landscape() != LandscapeType::Tropic {
        kind = PLANTFARMFIELD_TYPE[(random_func::random() & 0xF) as usize];
    }
    let (width, height) = (u32::from(ta.w), u32::from(ta.h));
    setup_farm_field_fence(ta.tile, height, kind, DiagDirection::DIAGDIR_NE, map, svc);
    setup_farm_field_fence(ta.tile, width, kind, DiagDirection::DIAGDIR_NW, map, svc);
    setup_farm_field_fence(
        ta.tile + tiles.diff(i32::from(ta.w) - 1, 0),
        height,
        kind,
        DiagDirection::DIAGDIR_SW,
        map,
        svc,
    );
    setup_farm_field_fence(
        ta.tile + tiles.diff(0, i32::from(ta.h) - 1),
        width,
        kind,
        DiagDirection::DIAGDIR_SE,
        map,
        svc,
    );
}
/// `PlantRandomFarmField`, with the landscape read at each original observation.
#[allow(
    clippy::cast_possible_wrap,
    reason = "PlantRandomFarmField keeps the original's implicit C++ integer conversions"
)]
fn plant_random_farm_field(
    i: *mut Industry,
    id: IndustryID,
    map: Map,
    s: &Services,
    landscape: &impl Fn() -> LandscapeType,
) {
    let location = location(i);
    let x = (u32::from(location.w) / 2)
        .wrapping_add(random_func::random() % 31)
        .wrapping_sub(16) as i32;
    let y = (u32::from(location.h) / 2)
        .wrapping_add(random_func::random() % 31)
        .wrapping_sub(16) as i32;
    let tile = map.coordinates().tile_add_wrap(
        location.tile,
        x,
        y,
        map.size_y,
        settings_game().construction.freeform_edges.get(),
    );
    if tile != TileIndex::INVALID_TILE {
        plant_farm_field(tile, id, map, s, landscape);
    }
}
/// `GetIndustryRustServices()`.
fn production() -> &'static Services {
    crate::command_post::world().industry()
}
pub(crate) fn tick_map(s: &Services) -> Map {
    let world = crate::map_func::World::new(s.shared());
    Map {
        size_x: world.dimensions.size_x(),
        size_y: world.size_y(),
    }
}
/// `PlantRandomFarmField`, reading the landscape from the game settings.
pub(crate) fn plant_random_farm_field_with_settings(
    i: *mut Industry,
    id: IndustryID,
    map: Map,
    s: &Services,
) {
    plant_random_farm_field(i, id, map, s, &|| {
        settings_game().game_creation.landscape.get()
    });
}
/// Perform a circular search around the Lumber Mill in order to find trees to cut.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ChopLumberMillTrees keeps the original's implicit C++ integer conversions"
)]
fn chop_lumber_mill_trees(i: *mut Industry, id: IndustryID, map: Map, s: &Services) {
    // Don't process lumber mill if cargo is not set up correctly.
    // SAFETY: A live slot of a live industry, under the game-state mutex; one field-sized load.
    if produced_count(i) == 0 || unsafe { !is_valid_cargo_type((*produced(i, 0)).cargo) } {
        return;
    }
    let location = location(i);
    let tiles = map.coordinates();
    let world = crate::map_func::World::new(s.shared());
    // We only want to cut trees if all tiles are completed.
    for tile_cur in location.tiles(tiles) {
        // TileBelongsToIndustry(tile_cur) && !IsIndustryCompleted(tile_cur)
        if tile_belongs_to_industry(&world, tile_cur, id) && !world.is_industry_completed(tile_cur)
        {
            return;
        }
    }
    let width = map.size_x;
    // 40x40 tiles to search.
    let mut spiral = crate::spiral::square(
        tiles.tile_x(location.tile),
        tiles.tile_y(location.tile),
        40,
        width,
        map.size_y,
    );
    while !spiral.is_end() {
        let tile = tiles.tile_xy(spiral.x, spiral.y);
        if world.is_tile_type(tile, TileType::MP_TREES)
            && world.asserted(move |m| get_tree_growth(m, tile)) >= TreeGrowthStage::Grown
        {
            // found a tree
            let b = build_fields();
            // SAFETY: The builder is process-lifetime state under the game-state mutex; two
            // field-sized stores.
            unsafe {
                (*b).sound_ctr = 1;
                (*b).sound_tile = tile.base();
            }
            tile::ambient_sound(tile, SoundFx::SND_38_LUMBER_MILL_1, s);

            crate::landscape_cmd::landscape_clear_as(
                tile,
                CompanyID::OWNER_NONE,
                DoCommandFlags::from_element(DoCommandFlag::Execute),
            );

            // Add according value to waiting cargo.
            let amount = scale_by_cargo_scale(45, false);
            // SAFETY: A live, in-bounds slot of a live industry, under the game-state mutex.
            unsafe {
                let p = produced(i, 0);
                (*p).waiting =
                    crate::math::clamp_to_u16(i64::from(u32::from((*p).waiting) + amount));
            }
            break;
        }
        spiral = spiral.advance(width, map.size_y);
    }
}
/// `TriggerIndustryProduction`.
///
/// SAFETY: Live serialized industry, immutable services and spec; callbacks retain no borrows of the industry.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TriggerIndustryProduction keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn trigger_industry_production(i: *mut Industry, services: &Services) {
    let indspec = spec_of(i);
    let cbm = callback_mask(indspec);
    // SAFETY: A live industry under the game-state mutex; one field-sized store.
    unsafe { (*i).was_cargo_delivered = 1 };
    if cbm.test(IndustryCallbackMask::ProductionCargoArrival)
        || cbm.test(IndustryCallbackMask::Production256Ticks)
    {
        if cbm.test(IndustryCallbackMask::ProductionCargoArrival) {
            industry_production_callback(i, 0, services);
        } else {
            set_window_dirty(
                WindowClass::WC_INDUSTRY_VIEW,
                WindowNumber::from(industry_index(i)),
            );
        }
    } else {
        for ita in 0..accepted_count(i) {
            let a = accepted(i, ita);
            let waiting = unsafe { (*a).waiting };
            // SAFETY: A live slot of a live industry, under the game-state mutex; one
            // field-sized load.
            if waiting == 0 || !is_valid_cargo_type(unsafe { (*a).cargo }) {
                continue;
            }
            for itp in 0..produced_count(i) {
                let p = produced(i, itp);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if !is_valid_cargo_type(unsafe { (*p).cargo }) {
                    continue;
                }
                let old = unsafe { (*p).waiting };
                let multiplier = unsafe { (*indspec).input_cargo_multiplier[ita][itp] };
                let product = i32::from(waiting).wrapping_mul(i32::from(multiplier));
                unsafe {
                    (*p).waiting = crate::math::clamp_to_u16(i64::from(
                        i32::from(old).wrapping_add(product / 256),
                    ));
                };
            }
            unsafe { (*a).waiting = 0 };
        }
    }
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    unsafe {
        trigger_industry_randomisation(
            i,
            IndustryRandomTrigger::CargoReceived,
            services.shared().map().size_x(),
            services,
        );
        trigger_industry_animation(
            i,
            IndustryAnimationTrigger::CargoReceived,
            services.shared().map().size_x(),
            services,
        );
    }
}
/// `IndustryProductionCallback`'s `deref_ind_prod`: the register `field` names where the
/// group's values are indirect, else `field` itself.
#[allow(
    clippy::cast_sign_loss,
    reason = "deref_ind_prod passes its int field to GetRegister's uint as the original's implicit C++ integer conversion"
)]
fn deref_ind_prod(field: i32, use_register: bool) -> i32 {
    if use_register {
        crate::newgrf_spritegroup::get_register(field as u32)
    } else {
        field
    }
}
/// `it->waiting = ClampTo<uint16_t>(it->waiting - amount * multiplier)`, of
/// `IndustryProductionCallback`.
fn take_cargo(a: *mut AcceptedCargo, amount: i32, multiplier: i32) {
    // SAFETY: A live slot of the industry being produced for.
    unsafe {
        (*a).waiting = crate::math::clamp_to_u16(i64::from(
            i32::from((*a).waiting).wrapping_sub(amount.wrapping_mul(multiplier)),
        ));
    }
}
/// `it->waiting = ClampTo<uint16_t>(it->waiting + std::max(amount, 0) * multiplier)`, of
/// `IndustryProductionCallback`.
fn give_cargo(p: *mut ProducedCargo, amount: i32, multiplier: i32) {
    // SAFETY: A live slot of the industry being produced for.
    unsafe {
        (*p).waiting = crate::math::clamp_to_u16(i64::from(
            i32::from((*p).waiting).wrapping_add(amount.max(0).wrapping_mul(multiplier)),
        ));
    }
}
/// The `ShowErrorMessage` of `IndustryProductionCallback`'s two aborts: `STR_NEWGRF_BUGGY` with
/// the spec's file name, and `detail`.
fn show_production_callback_error(spec: *const IndustrySpec, detail: &EncodedString, s: &Services) {
    // SAFETY: A live spec, whose file the original dereferences.
    let grffile =
        unsafe { crate::newgrf::GRFFileRef::of(s.shared(), (*spec).grf_prop.props.grffile.cast()) };
    crate::error::show_error_message(
        &get_encoded_string(
            STR_NEWGRF_BUGGY,
            &[StringParameterData::String(grffile.filename())],
        ),
        detail,
        crate::error::WarningLevel::WL_WARNING,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}
/// `IndustryProductionCallback`'s error for a callback that repeats endlessly.
fn endless_production_callback_error(spec: *const IndustrySpec, s: &Services) {
    // SAFETY: A live spec.
    let name = u64::from(unsafe { (*spec).name });
    show_production_callback_error(
        spec,
        &get_encoded_string(
            STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
            &[StringParameterData::Empty, Integer(name)],
        ),
        s,
    );
}
/// `IndustryProductionCallback`'s error for a result marked invalid on load.
fn invalid_cargo_production_callback_error(
    spec: *const IndustrySpec,
    i: *mut Industry,
    s: &Services,
) {
    // SAFETY: A live spec and industry.
    let (name, tile) = unsafe { (u64::from((*spec).name), u64::from(location_tile(i).base())) };
    show_production_callback_error(
        spec,
        &get_encoded_string(
            STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
            &[StringParameterData::Empty, Integer(name), Integer(tile)],
        ),
        s,
    );
}
/// `IndustryProductionCallback`, for the C++ facade.
///
/// # Safety
/// `i` is a live industry, and `services` the industry table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_production_callback(
    i: *mut Industry,
    reason: i32,
    services: *const Services,
) {
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    industry_production_callback(i, reason, unsafe { &*services });
}
/// `IndustryProductionCallback`: get the industry production callback and apply it to the
/// industry `i`. `reason` is the reason it is called (0 = incoming cargo, 1 = periodic tick
/// callback).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IndustryProductionCallback keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn industry_production_callback(i: *mut Industry, reason: i32, s: &Services) {
    let spec = spec_of(i);
    let behaviour = behaviour(spec);
    let mut object = resolver::IndustriesResolverObject::new(
        s.resolver(),
        // SAFETY: A live industry under the game-state mutex; the callee keeps no reference to
        // it.
        &resolver::IndustriesResolverArgs::new(unsafe { location_tile(i) }, i, industry_type(i)),
    );
    if behaviour.test(IndustryBehaviour::ProdCallbackRandom) {
        object.base.callback_param1 = random_func::random();
    }
    let mut multiplier = 1;
    if behaviour.test(IndustryBehaviour::ProdMultiHandling) {
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        multiplier = unsafe { i32::from((*i).prod_level) };
    }
    object.base.callback_param2 = reason as u32;

    for loop_ in 0u32.. {
        // limit the number of calls to break infinite loops.
        // 'loop' is provided as 16 bits to the newgrf, so abort when those are exceeded.
        if loop_ >= 0x10000 {
            // display error message; abort the function early, this error isn't critical and
            // will allow the game to continue to run
            endless_production_callback_error(spec, s);
            break;
        }

        sb(&mut object.base.callback_param2, 8, 16, loop_);
        let group = object.resolve_industry_production_sprite_group();
        if group.is_null() {
            break;
        }
        // SAFETY: The group the resolution returned, which lives until the loader's next reset.
        let group = unsafe { crate::newgrf_spritegroup::ProductionGroup::new(group) };

        if group.version() == 0xFF {
            // Result was marked invalid on load, display error message; abort the function
            // early, this error isn't critical and will allow the game to continue to run
            invalid_cargo_production_callback_error(spec, i, s);
            break;
        }

        let deref = group.version() >= 1;

        if group.version() < 2 {
            // Callback parameters map directly to industry cargo slot indices
            for n in 0.. {
                if n >= group.num_input() || n >= accepted_count(i) {
                    break;
                }
                let a = accepted(i, n);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if !is_valid_cargo_type(unsafe { (*a).cargo }) {
                    continue;
                }
                take_cargo(
                    a,
                    deref_ind_prod(i32::from(group.subtract_input(n)), deref),
                    multiplier,
                );
            }
            for n in 0.. {
                if n >= group.num_output() || n >= produced_count(i) {
                    break;
                }
                let p = produced(i, n);
                // SAFETY: A live slot of a live industry, under the game-state mutex; one
                // field-sized load.
                if !is_valid_cargo_type(unsafe { (*p).cargo }) {
                    continue;
                }
                give_cargo(
                    p,
                    deref_ind_prod(i32::from(group.add_output(n)), deref),
                    multiplier,
                );
            }
        } else {
            // Callback receives list of cargos to apply for, which need to have their cargo
            // slots in industry looked up
            for n in 0..group.num_input() {
                // SAFETY: A live industry under the game-state mutex; the callee keeps no
                // reference to it.
                let Some(slot) = (unsafe { get_cargo_accepted(i, group.cargo_input(n)) }) else {
                    continue;
                };
                take_cargo(
                    accepted(i, slot),
                    deref_ind_prod(i32::from(group.subtract_input(n)), deref),
                    multiplier,
                );
            }
            for n in 0..group.num_output() {
                // SAFETY: A live industry under the game-state mutex; the callee keeps no
                // reference to it.
                let Some(slot) = (unsafe { get_cargo_produced(i, group.cargo_output(n)) }) else {
                    continue;
                };
                give_cargo(
                    produced(i, slot),
                    deref_ind_prod(i32::from(group.add_output(n)), deref),
                    multiplier,
                );
            }
        }

        let again = deref_ind_prod(i32::from(group.again()), deref);
        if again == 0 {
            break;
        }

        sb(&mut object.base.callback_param2, 24, 8, again as u32);
    }

    set_window_dirty(
        WindowClass::WC_INDUSTRY_VIEW,
        WindowNumber::from(industry_index(i)),
    );
}

/// `StartupIndustryDailyChanges`: initialize the variables that will maintain the daily
/// industry change system. `init_counter` specifies if the counter is required to be
/// initialized.
/// The map's size limits bound the shift.
pub(crate) fn startup_industry_daily_changes(map_bits: u32, init_counter: bool) {
    let fields = build_fields();
    unsafe {
        // After getting map size, it needs to be scaled appropriately and divided by 31,
        // which stands for the days in a month.
        // Using just 31 will make it so that a monthly reset (based on the real number of
        // days of that month) would not be needed.
        // Since it is based on "fractional parts", the leftover days will not make much of
        // a difference on the overall total number of changes performed
        (*fields).daily_increment = (1u32 << map_bits) / 31;
        // A new game or a savegame from an older version will require the counter to be
        // initialized
        if init_counter {
            (*fields).daily_counter = 0;
        }
    }
}

/// `ind->text.clear(); if (!text.empty()) ind->text = text;`.
/// # Safety
/// Live industry with no other borrow of its text; `text` is a live byte span.
pub(crate) unsafe fn set_text(i: *mut Industry, text: crate::services::ByteSpan) {
    // SAFETY: The caller's contract; the bytes are copied before the old text is freed.
    unsafe { (*i).text = crate::industrytype::NativeVec::from_vec(text.bytes().to_vec()) };
}
/// `Industry::industries[type]`: the industry IDs of each type, in ascending order.
fn industries_of_type(kind: IndustryType) -> *mut Vec<IndustryID> {
    // SAFETY: The process-lifetime builder; the address of one element, with no reference formed.
    unsafe { &raw mut (*INDUSTRY_BUILDER.get()).registry[usize::from(kind.base())] }
}
/// `Industry::industries[type].size()`.
fn industries_of_type_count(kind: IndustryType) -> usize {
    // SAFETY: The builder's registry; the borrow ends with the read.
    unsafe { (&*industries_of_type(kind)).len() }
}
/// `Industry::industries[type][n]`.
fn industries_of_type_at(kind: IndustryType, n: usize) -> IndustryID {
    // SAFETY: The builder's registry; the borrow ends with the copy.
    unsafe { (&*industries_of_type(kind))[n] }
}
/// `Industry::industries[type].insert(index)`: add the industry to its type's sorted registry.
pub(crate) fn industry_registry_insert(kind: IndustryType, id: IndustryID) {
    // SAFETY: The builder's registry, of which no other borrow is held.
    let registry = unsafe { &mut *industries_of_type(kind) };
    if let Err(index) = registry.binary_search(&id) {
        registry.insert(index, id);
    }
}
/// `Industry::industries[type].erase(index)`: remove the industry from its type's registry.
pub(crate) fn industry_registry_erase(kind: IndustryType, id: IndustryID) {
    // SAFETY: The builder's registry, of which no other borrow is held.
    let registry = unsafe { &mut *industries_of_type(kind) };
    if let Ok(index) = registry.binary_search(&id) {
        registry.remove(index);
    }
}
/// `InitializeIndustries`: the total the build data is reset to is read from the registry just
/// cleared. The sound counter keeps its value, as in the original.
pub(crate) fn initialize_industries() {
    for kind in industry_types() {
        // SAFETY: The builder's registry, of which no other borrow is held.
        unsafe { (*industries_of_type(kind)).clear() };
    }
    // SAFETY: The builder's own field.
    unsafe { (*build_fields()).sound_tile = 0 };
    industry_build_data_reset();
}
/// `Industry::GetIndustryTypeCount`, for C++, whose caller holds the assertion.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetIndustryTypeCount's static_cast<uint16_t> of the registry size"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_type_count(kind: u8) -> u16 {
    industries_of_type_count(IndustryType::from_base(kind)) as u16
}

/// `Industry::location.tile`, the one field of the location a caller reads.
///
/// # Safety
/// `i` is a live industry, with no callback running during the read.
pub(crate) unsafe fn location_tile(i: *const Industry) -> TileIndex {
    tile(i)
}
/// SAFETY: Live serialized industry; no callback occurs while reading its cargoes.
#[allow(
    clippy::cast_possible_truncation,
    reason = "FindSubsidyIndustryCargoRoute counts the valid produced cargoes as uint"
)]
pub(crate) unsafe fn subsidy_produced_count(i: *const Industry) -> u32 {
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    unsafe { &(*i).produced }
        .iter()
        .filter(|p| is_valid_cargo_type(p.cargo))
        .count() as u32
}
/// Return the slot of the valid produced cargo with ordinal `number`.
///
/// Returns `None` when `number` is not below the valid cargo count, where the original's loop
/// ends without a match (original callers draw a random cargo ordinal below the valid count).
///
/// # Safety
/// Live serialized industry.
pub(crate) unsafe fn subsidy_produced_slot(i: *const Industry, number: u32) -> Option<usize> {
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    unsafe { &(*i).produced }
        .iter()
        .enumerate()
        .filter(|(_, p)| is_valid_cargo_type(p.cargo))
        .nth(number as usize)
        .map(|(slot, _)| slot)
}
/// The cargo, transported fraction and production of produced slot `slot` in last month,
/// read in that order.
///
/// # Safety
/// Live serialized industry; `slot` is one of its produced slots.
pub(crate) unsafe fn subsidy_produced(i: *const Industry, slot: usize) -> (CargoType, u8, u16) {
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    let p = unsafe { &(&(*i).produced)[slot] };
    let cargo_type = p.cargo;
    let history = p.history[usize::from(LAST_MONTH)];
    let trans = history.pct_transported();
    let total = history.production;
    (cargo_type, trans, total)
}
/// `Industry::IsCargoAccepted(cargo)`: test if this industry accepts a specific cargo. The
/// cargo is not checked, so `INVALID_CARGO` matches an empty slot.
///
/// # Safety
/// Live serialized industry; same accepted-slot predicate as `IsCargoAccepted`.
pub(crate) unsafe fn accepts_cargo(i: *const Industry, cargo: CargoType) -> bool {
    // SAFETY: A live industry under the game-state mutex; nothing changes its slots while the
    // borrow lasts.
    unsafe { &(*i).accepted }.iter().any(|a| a.cargo == cargo)
}
/// `Industry::IsCargoProduced(cargo)`: test if this industry produces a specific cargo, as
/// [`accepts_cargo`].
///
/// # Safety
/// Live serialized industry.
#[expect(unsafe_code, reason = "a short borrow of the live industry's slots")]
pub(crate) unsafe fn produces_cargo(i: *const Industry, cargo: CargoType) -> bool {
    // SAFETY: As `accepts_cargo`.
    unsafe { &(*i).produced }.iter().any(|p| p.cargo == cargo)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDIndustryConflictKinds" ["industry"] => crate::industry::ConflictKinds {
        kinds,
    };
    "OpenTTDIndustryTilePolicyServices" ["industry"] => crate::industry::TilePolicyServices {
        object_in_way,
        command_checks,
    };
    "OpenTTDIndustryTileAcceptance" ["industry"] => crate::industry::TileAcceptance {
        cargo,
        amount,
        accepts_all,
        accepts_callback,
        amount_callback,
    };
    "OpenTTDIndustryCargoLists" ["industry"] => crate::industry::CargoLists {
        produced,
        accepted,
    };
    "OpenTTDIndustryLayoutTile" ["industry"] => crate::industry::LayoutTile {
        x,
        y,
        gfx,
    };
    "OpenTTDIndustryConstructionRequest" ["industry"] => crate::industry::ConstructionRequest {
        layout,
        town,
        layout_index,
        tile,
        size_x,
        size_y,
        random_bits,
        kind => type,
        founder,
    };
}

#[cfg(test)]
mod registry_tests {
    use super::*;

    /// `Industry::industries` is a `std::set` for each type: ascending, without duplicates, and
    /// erasing an absent ID changes nothing. `InitializeIndustries` empties every type and resets
    /// the build data to that empty total, but keeps the sound counter. The game loop builds
    /// industries and the main thread reads a type's count for the small map, so both see one
    /// registry.
    #[test]
    fn the_type_registry_is_ascending_and_cleared_before_the_build_data() {
        let _industries = record::fixture::TestIndustries::new();
        let [kind, other] = [3, 4].map(IndustryType::from_base);
        let ids = |kind| -> Vec<u16> {
            (0..industries_of_type_count(kind))
                .map(|n| industries_of_type_at(kind, n).base())
                .collect()
        };
        for id in [9, 1, 9, 5] {
            industry_registry_insert(kind, IndustryID::from_base(id));
        }
        assert_eq!(ids(kind), [1, 5, 9]);
        let count = std::thread::spawn(|| openttd_rust_industry_type_count(3));
        assert_eq!(count.join().unwrap(), 3);
        industry_registry_erase(kind, IndustryID::from_base(5));
        industry_registry_erase(kind, IndustryID::from_base(99));
        assert_eq!((ids(kind), ids(other)), (vec![1, 9], vec![]));
        industry_registry_insert(kind, IndustryID::from_base(5));
        assert_eq!(ids(kind), [1, 5, 9]);

        industry_build_data_reset();
        let b = build_fields();
        // SAFETY: The builder's own fields, in a process with one test.
        unsafe {
            assert_eq!((*b).wanted_inds, 3 << 16);
            (*b).sound_tile = 7;
            (*b).sound_ctr = 9;
            (*industry_type_build_data(other)).max_wait = 6;
        }
        initialize_industries();
        assert_eq!(ids(kind), []);
        // SAFETY: As above.
        unsafe {
            assert_eq!(((*b).wanted_inds, (*b).sound_tile), (0, 0));
            assert_eq!(std::mem::take(&mut (*b).sound_ctr), 9);
            assert_eq!((*industry_type_build_data(other)).max_wait, 1);
        }
    }
}

#[cfg(test)]
mod delivery_tests {
    use super::*;

    #[test]
    fn delivery_uses_first_valid_slot_and_preserves_history() {
        let mut industry = record::fixture::industry(IndustryID::from_base(0));
        for (cargo, waiting) in [(7, 65530), (7, 42), (255, 0)] {
            let mut a = AcceptedCargo::new(CargoType::from_base(cargo));
            a.waiting = waiting;
            industry.accepted.push(a);
        }
        let owner = &raw mut industry;
        unsafe {
            assert_eq!(get_cargo_accepted(owner, CargoType::from_base(7)), Some(0));
            assert_eq!(get_cargo_accepted(owner, CargoType::INVALID_CARGO), None);
            assert_eq!(get_cargo_accepted(owner, CargoType::from_base(8)), None);
            // Saturated stockpiles still create history and update last_accepted.
            for (pieces, amount, waiting, date) in [(20, 5, 65535, -12), (20, 0, 65535, 73)] {
                assert_eq!(
                    accept_delivery(owner, 0, pieces, || {
                        crate::timer_game_economy::EconomyDate::from_base(date)
                    }),
                    amount
                );
                assert_eq!(industry.accepted[0].waiting, waiting);
                assert_eq!(industry.accepted[0].last_accepted.base(), date);
                assert_eq!(
                    (*industry.accepted[0].history)[usize::from(THIS_MONTH)].accepted,
                    5
                );
                assert_eq!(industry.accepted[1].waiting, 42);
                assert!(industry.accepted[1].history.is_null());
            }
            industry.accepted[0].waiting = 0;
            (*industry.accepted[0].history)[usize::from(THIS_MONTH)].accepted = 65530;
            let history = industry.accepted[0].history;
            assert_eq!(
                accept_delivery(owner, 0, 10, || {
                    crate::timer_game_economy::EconomyDate::from_base(99)
                }),
                10
            );
            assert_eq!(industry.accepted[0].history, history);
            assert_eq!((*history)[usize::from(THIS_MONTH)].accepted, 4);
            assert_eq!((*history)[usize::from(LAST_MONTH)].accepted, 0);
        }
    }
}

/// Native `industry.h::IndustryControlFlag`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryControlFlag(u8);

impl IndustryControlFlag {
    /// Ignore rolls to decrease when evaluating industry production changes.
    pub const NoProductionDecrease: Self = Self(0);
    /// Ignore rolls to increase when evaluating industry production changes.
    pub const NoProductionIncrease: Self = Self(1);
    /// Prevent closure for production level or time since delivery, except an
    /// already announced closure.
    pub const NoClosure: Self = Self(2);
    /// Production level is externally controlled.
    pub const ExternalProdLevel: Self = Self(3);
    /// Native `IndustryControlFlag::End`.
    pub const End: Self = Self(4);
}

/// Native `IndustryControlFlags`; elements are `IndustryControlFlag` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryControlFlags(u8);
crate::strong_typedef_type::impl_base!(IndustryControlFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(
    IndustryControlFlags, IndustryControlFlag, u8;
    EMPTY, from_element, test, any, with
);
impl IndustryControlFlags {
    /// Native valid control bits.
    pub const MASK: u8 = (1 << IndustryControlFlag::End.0) - 1;
    /// Native `BaseBitSet::IsValid`: no bit outside the defined flags is set.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 & !Self::MASK == 0
    }
}

/// Consecutive economy years without production before a processing industry may close.
pub const PROCESSING_INDUSTRY_ABANDONMENT_YEARS: crate::timer_game_economy::EconomyYear =
    crate::timer_game_economy::EconomyYear::from_base(5);
/// Production level indicating that the industry will actually close.
pub const PRODLEVEL_CLOSURE: u8 = 0;
/// Below this production level, the industry is set to be closing.
pub const PRODLEVEL_MINIMUM: u8 = 4;
/// Default level of a newly created industry.
pub const PRODLEVEL_DEFAULT: u8 = 16;
/// Industry running at full speed.
pub const PRODLEVEL_MAXIMUM: u8 = 128;

/// Native industry-directory invalidation reasons from `industry.h`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryDirectoryInvalidateWindowData(u8);
crate::enum_type::impl_underlying!(IndustryDirectoryInvalidateWindowData, u8; to_underlying);
impl IndustryDirectoryInvalidateWindowData {
    /// Rebuild the directory.
    pub const IDIWD_FORCE_REBUILD: Self = Self(0);
    /// Update for a production change.
    pub const IDIWD_PRODUCTION_CHANGE: Self = Self(1);
    /// Resort the directory.
    pub const IDIWD_FORCE_RESORT: Self = Self(2);
}

#[cfg(test)]
mod clear_tile_tests;
#[cfg(test)]
mod production_policy_tests {
    use super::*;
    use crate::industry_type::{INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS};
    use crate::newgrf_spritegroup;
    use crate::random_func::{Randomizer, testing::GAME};
    use std::cell::Cell;

    thread_local! {
        /// The station catchment table this thread's test stored: its shared table names
        /// this thread's map statics, so another test thread must not read it.
        static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
            const { Cell::new(ptr::null()) };
    }
    /// `Services::station_catchment`: the calling thread's `CATCHMENT`.
    extern "C" fn catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT.get()
    }
    fn services(shared: &crate::services::Services) -> Services {
        Services {
            shared,
            ..Services::TEST_TABLE
        }
    }

    // A run stores count, first pair, and per-pair uint32 deltas. Every pair is
    // expanded and checked; this is lossless compression, not a digest/sample.
    fn parameters(tokens: &[&str]) -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        for token in tokens {
            let fields: Vec<u32> = token.split(':').map(|v| v.parse().unwrap()).collect();
            assert_eq!(fields.len(), 5);
            assert!(fields[0] != 0);
            for n in 0..fields[0] {
                pairs.push((
                    fields[1].wrapping_add(n.wrapping_mul(fields[3])),
                    fields[2].wrapping_add(n.wrapping_mul(fields[4])),
                ));
            }
        }
        pairs
    }
    /// `ReportNewsProductionChangeIndustry`: the smooth increase or decrease headline with
    /// the cargo name, the industry and `abs(percent)`, as an industry news item whose type
    /// follows `WhoCanServiceIndustry` (nobody, for an industry with no station nearby).
    #[test]
    fn report_news_production_change_industry_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        let shared = Box::leak(Box::new(crate::services::Services {
            station_catchment: catchment,
            ..crate::services::fixture()
        }));
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            ..crate::test_tables::CATCHMENT
        })));
        let services = services(shared);
        let owner = Box::into_raw(Box::new(record::fixture::industry(IndustryID::from_base(
            12,
        ))));
        let named = |name| crate::cargotype::CargoSpec {
            name: crate::strings_type::StringID::from_base(name),
            ..crate::cargotype::CargoSpec::DEFAULT
        };
        let _registry = crate::cargo_registry::TestCargoRegistry::new()
            .spec(3, named(0x903))
            .spec(4, named(0x904));
        take();
        report_news_production_change_industry(owner, CargoType::from_base(3), 25, &services);
        report_news_production_change_industry(owner, CargoType::from_base(4), -40, &services);
        let news = |id, cargo, percent| Effect::News {
            headline: encoded(id, &[Param::N(cargo), Param::N(12), Param::N(percent)]),
            r#type: NewsType::IndustryNobody,
            style: NewsStyle::Thin,
            flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
            ref1: NewsReference::Industry(IndustryID::from_base(12)),
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::Invalid,
        };
        assert_eq!(
            take(),
            [
                news(
                    STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH.base(),
                    0x903,
                    25
                ),
                news(
                    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH.base(),
                    0x904,
                    40
                ),
            ]
        );
        drop(unsafe { Box::from_raw(owner) });
    }

    /// The tables the news of an industry reach.
    fn news_services() -> Services {
        use crate::test_tables::{unreachable1, unreachable3, unreachable4};
        crate::map_func::fixture::without_tiles(6, 0, true);
        let shared = Box::leak(Box::new(crate::services::Services {
            station_catchment: catchment,
            map: crate::map_func::fixture::statics(),
            ..crate::services::fixture()
        }));
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            ..crate::test_tables::CATCHMENT
        })));
        let mut s = services(shared);
        s.resolver = Box::leak(Box::new(resolver::ResolverServices {
            shared,
            tile: ptr::null(),
            unhandled: unreachable4,
            existing_town: unreachable1,
            make_town: unreachable3,
        }));
        s
    }
    /// The station catchment table `services`' shared table returns to this thread.
    fn stored_catchment(services: &Services) -> *const crate::station::CatchmentServices {
        (services.shared().station_catchment)()
    }
    /// Each thread's news tables return the catchment table that thread stored, whose map
    /// statics are its own: another test thread's `news_services` neither replaces it nor
    /// hands this thread its map statics.
    #[test]
    fn news_catchment_is_the_calling_threads_own() {
        let services = news_services();
        let saved = stored_catchment(&services);
        let other = std::thread::spawn(|| {
            let services = news_services();
            let table = stored_catchment(&services);
            assert_eq!(
                unsafe { (*(*table).shared).map },
                crate::map_func::fixture::statics()
            );
            table as usize
        })
        .join()
        .unwrap();
        assert_eq!(stored_catchment(&services), saved);
        assert_ne!(saved as usize, other);
        assert_eq!(
            unsafe { (*(*saved).shared).map },
            crate::map_func::fixture::statics()
        );
    }
    /// A `NewGRF` text as `MapGRFStringID` maps it (`MakeStringID(TEXT_TAB_NEWGRF_START, 1)`),
    /// above `STR_LAST_STRINGID`: a custom news text.
    fn custom_text() -> u32 {
        crate::strings_func::make_string_id(
            crate::strings_type::StringTab::TEXT_TAB_NEWGRF_START,
            crate::strings_type::StringIndexInTab::from_base(1),
        )
        .base()
    }
    /// Industry 12 of type `kind`, which no other test uses, at tile 0x500 whose spec has
    /// `name` 0x77 and the given `new_industry_text`; the caller restores the spec.
    fn news_industry(kind: IndustryType, new_industry_text: u32) -> (*mut Industry, (u32, u32)) {
        let spec = crate::industrytype::get_industry_spec(kind);
        let saved = unsafe { ((*spec).name, (*spec).new_industry_text) };
        unsafe {
            (*spec).name = 0x77;
            (*spec).new_industry_text = new_industry_text;
        }
        let mut industry = record::fixture::industry(IndustryID::from_base(12));
        industry.r#type = kind;
        industry.location.tile = TileIndex::from_base(0x500);
        industry.town = Box::leak(Box::new(crate::town::record::fixture::town(
            crate::town_type::TownID::from_base(5),
        )));
        (Box::into_raw(Box::new(industry)), saved)
    }
    fn restore_spec(kind: IndustryType, saved: (u32, u32)) {
        let spec = crate::industrytype::get_industry_spec(kind);
        unsafe {
            (*spec).name = saved.0;
            (*spec).new_industry_text = saved.1;
        }
    }

    /// `AdvertiseIndustryOpening`: a custom (`> STR_LAST_STRINGID`) text takes the spec name,
    /// `STR_TOWN_NAME` and the town; a built-in text the spec name and the town. Then the
    /// industry-open news item and the AI and game events.
    #[test]
    fn advertise_industry_opening_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        use crate::script_event_types::ScriptEvent;
        for (text, params) in [
            (
                custom_text(),
                vec![
                    Param::N(0x77),
                    Param::N(STR_TOWN_NAME.base().into()),
                    Param::N(5),
                ],
            ),
            (0x0800, vec![Param::N(0x77), Param::N(5)]),
        ] {
            let (owner, saved) = news_industry(IndustryType::from_base(201), text);
            let _services = news_services();
            take();
            policy::advertise(owner);
            let event = ScriptEvent::industry_open(IndustryID::from_base(12));
            assert_eq!(
                take(),
                [
                    Effect::News {
                        headline: encoded(text, &params),
                        r#type: NewsType::IndustryOpen,
                        style: NewsStyle::Thin,
                        flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
                        ref1: NewsReference::Industry(IndustryID::from_base(12)),
                        ref2: NewsReference::None,
                        data: None,
                        advice_type: AdviceType::Invalid,
                    },
                    Effect::ScriptEventNew(event),
                    Effect::ScriptEventNew(event),
                ]
            );
            restore_spec(IndustryType::from_base(201), saved);
            drop(unsafe { Box::from_raw(owner) });
        }
    }

    /// The news of `ChangeIndustryProduction`. Closing raises the close events first, then a
    /// tile news item at `location.tile + TileDiffXY(1, 1)` whose headline takes
    /// `STR_FORMAT_INDUSTRY_NAME` (or `STR_TOWN_NAME` for a custom text), the town and the
    /// spec name. Otherwise a built-in text takes the industry and a custom one the town
    /// name, town and spec name, as an industry news item of the servicing category.
    #[test]
    fn change_industry_production_news_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        use crate::script_event_types::ScriptEvent;
        let flags = NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]);
        let item = |headline, r#type, ref1| Effect::News {
            headline,
            r#type,
            style: NewsStyle::Thin,
            flags,
            ref1,
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::Invalid,
        };
        let (owner, saved) = news_industry(IndustryType::from_base(200), 0x0800);
        let s = news_services();
        let close = ScriptEvent::industry_close(IndustryID::from_base(12));
        let tile = NewsReference::Tile(TileIndex::from_base(0x500 + s.shared().map().size_x() + 1));
        let industry = NewsReference::Industry(IndustryID::from_base(12));
        let news = |text: u32, closing: bool| {
            change_industry_production_news(owner, StringID::from_base(text), closing, &s);
        };
        take();
        news(0x0900, true);
        assert_eq!(
            take(),
            [
                Effect::ScriptEventNew(close),
                Effect::ScriptEventNew(close),
                item(
                    encoded(
                        0x0900,
                        &[
                            Param::N(STR_FORMAT_INDUSTRY_NAME.base().into()),
                            Param::N(5),
                            Param::N(0x77)
                        ]
                    ),
                    NewsType::IndustryClose,
                    tile
                ),
            ]
        );
        news(custom_text(), true);
        assert_eq!(
            take(),
            [
                Effect::ScriptEventNew(close),
                Effect::ScriptEventNew(close),
                item(
                    encoded(
                        custom_text(),
                        &[
                            Param::N(STR_TOWN_NAME.base().into()),
                            Param::N(5),
                            Param::N(0x77)
                        ]
                    ),
                    NewsType::IndustryClose,
                    tile
                ),
            ]
        );
        news(0x0900, false);
        assert_eq!(
            take(),
            [item(
                encoded(0x0900, &[Param::N(12)]),
                NewsType::IndustryNobody,
                industry
            )]
        );
        news(custom_text(), false);
        assert_eq!(
            take(),
            [item(
                encoded(
                    custom_text(),
                    &[
                        Param::N(STR_TOWN_NAME.base().into()),
                        Param::N(5),
                        Param::N(0x77)
                    ]
                ),
                NewsType::IndustryNobody,
                industry
            )]
        );
        restore_spec(IndustryType::from_base(200), saved);
        drop(unsafe { Box::from_raw(owner) });
    }

    /// `WhoCanServiceIndustry`'s 0, 1 and 2 select `IndustryNobody`, `IndustryOther` and
    /// `IndustryCompany`, as both original switches do.
    #[test]
    fn servicing_selects_the_original_news_types() {
        assert_eq!(
            servicing_news_type(Servicing::Nobody),
            NewsType::IndustryNobody
        );
        assert_eq!(
            servicing_news_type(Servicing::Other),
            NewsType::IndustryOther
        );
        assert_eq!(
            servicing_news_type(Servicing::Company),
            NewsType::IndustryCompany
        );
    }

    /// One corpus case's expected callback parameters, the calls made so far, the
    /// case's limit and amount, and the group the slot returns.
    struct Case {
        pairs: Vec<(u32, u32)>,
        calls: usize,
        limit: usize,
        amount: i32,
        again: i32,
        group: Box<newgrf_spritegroup::IndustryProductionSpriteGroup>,
    }
    thread_local! {
        static CASE: std::cell::RefCell<Option<Case>> = const { std::cell::RefCell::new(None) };
    }
    /// The industry type whose spec the corpus test borrows.
    const CORPUS_TYPE: IndustryType = IndustryType::from_base(203);
    /// The default group of the borrowed spec: any non-null address, since every group of the
    /// test's table is a native one answered by `production_group`, which checks that a live
    /// industry resolves this one and not `PURCHASE`.
    static ROOT: newgrf_spritegroup::SpriteGroup = newgrf_spritegroup::NATIVE_GROUP;
    static PURCHASE: newgrf_spritegroup::SpriteGroup = newgrf_spritegroup::NATIVE_GROUP;
    const CORPUS_ID: IndustryID = IndustryID::from_base(9);
    /// The case's errors and industry-window repaints since the last call; each error is
    /// checked against `expected`, the warning of the case's abort.
    fn corpus_effects(expected: Option<&crate::news_func::testing::Effect>) -> (u32, u32) {
        let errors = crate::news_func::testing::take();
        for error in &errors {
            assert_eq!(Some(error), expected, "the production callback's warning");
        }
        let windows = crate::window_func::testing::take();
        let dirty = crate::window_func::testing::Effect::SetWindowDirty(
            WindowClass::WC_INDUSTRY_VIEW,
            WindowNumber::from(CORPUS_ID),
        );
        assert!(windows.iter().all(|e| *e == dirty), "{windows:?}");
        (
            u32::try_from(errors.len()).unwrap(),
            u32::try_from(windows.len()).unwrap(),
        )
    }
    /// The resolution of the root group: the case's next callback parameters are checked
    /// and counted; past the case's limit it resolves to nothing, else to the case's
    /// production group, whose indirect amounts it writes to the temporary registers the
    /// group's members name.
    unsafe extern "C" fn production_group(
        root: *const newgrf_spritegroup::SpriteGroup,
        ro: *mut newgrf_spritegroup::ResolverObject,
    ) -> newgrf_spritegroup::ResultValue {
        assert_eq!(root, (&raw const ROOT).cast());
        // SAFETY: The record being resolved.
        let parameters = unsafe { ((*ro).callback_param1, (*ro).callback_param2) };
        CASE.with_borrow_mut(|case| {
            let case = case.as_mut().expect("a corpus case");
            assert_eq!(
                case.pairs.get(case.calls),
                Some(&parameters),
                "callback {}",
                case.calls
            );
            case.calls += 1;
            if case.calls > case.limit {
                return newgrf_spritegroup::ResolverResult::Monostate.into();
            }
            if case.group.version >= 1 && case.group.version != 0xFF {
                // `DoResolve` cleared the temporary registers before this resolution.
                for n in 0..3 {
                    newgrf_spritegroup::set_register(n, case.amount);
                    newgrf_spritegroup::set_register(n + 3, case.amount);
                }
                newgrf_spritegroup::set_register(6, case.again);
            }
            let group = ptr::from_ref(&*case.group).cast();
            newgrf_spritegroup::ResolverResult::IndustryProductionSpriteGroup(group).into()
        })
    }
    const PRODUCTION_TABLE: newgrf_spritegroup::Services =
        newgrf_spritegroup::native_table(production_group);
    extern "C" fn production_table() -> *const newgrf_spritegroup::Services {
        &PRODUCTION_TABLE
    }

    /// A corpus case's industry of the borrowed type: production level `level`, and three
    /// accepted and three produced slots, the first of each of cargo `cargo`.
    fn corpus_industry(cargo: u8, level: u8) -> Industry {
        let mut industry = record::fixture::industry(CORPUS_ID);
        industry.r#type = CORPUS_TYPE;
        industry.prod_level = level;
        for (cargo, waiting) in [(cargo, 65535), (255, 15), (3, 1)] {
            let mut a = AcceptedCargo::new(CargoType::from_base(cargo));
            a.waiting = waiting;
            industry.accepted.push(a);
        }
        for (cargo, waiting) in [(cargo, 65535), (255, 15), (8, 1)] {
            industry.produced.push(ProducedCargo {
                waiting,
                ..ProducedCargo::new(CargoType::from_base(cargo))
            });
        }
        industry
    }
    /// The fields of the borrowed spec the corpus sets: its behaviour, file and default and
    /// purchase groups.
    type CorpusSpec = (
        u32,
        *const std::ffi::c_void,
        *const crate::newgrf_spritegroup::SpriteGroup,
        *const crate::newgrf_spritegroup::SpriteGroup,
    );
    /// Replace the borrowed spec's corpus fields in place; return the previous ones and the
    /// spec's name.
    #[allow(
        unsafe_code,
        reason = "field-sized accesses to the borrowed spec of the process-wide table"
    )]
    fn swap_corpus_spec(fields: CorpusSpec) -> (CorpusSpec, u32) {
        use crate::newgrf_commons::StandardSpriteGroup;
        let group = |group: StandardSpriteGroup| usize::try_from(group.to_underlying()).unwrap();
        let (default, purchase) = (
            group(StandardSpriteGroup::Default),
            group(StandardSpriteGroup::Purchase),
        );
        let spec = crate::industrytype::get_industry_spec(CORPUS_TYPE);
        // SAFETY: The spec table lives for the process; only this test uses this type, and
        // each access is one field.
        unsafe {
            let props = &raw mut (*spec).grf_prop.props;
            let previous = (
                std::mem::replace(&mut (*spec).behaviour, fields.0),
                std::mem::replace(&mut (*props).grffile, fields.1),
                std::mem::replace(&mut (*props).spritegroups[default], fields.2),
                std::mem::replace(&mut (*props).spritegroups[purchase], fields.3),
            );
            (previous, (*spec).name)
        }
    }
    /// The warning `IndustryProductionCallback` shows for a version-0xFF group, or for an
    /// endless repeat otherwise: `STR_NEWGRF_BUGGY` with the file name, and the detail with an
    /// empty first parameter, the spec's name and, for the invalid cargo, the tile.
    fn corpus_warning(version: u8, name: u32, tile: u32) -> crate::news_func::testing::Effect {
        use crate::news_func::testing::{Param, encoded};
        let (detail, numbers) = if version == 0xFF {
            (
                STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
                vec![Param::N(u64::from(name)), Param::N(u64::from(tile))],
            )
        } else {
            (
                STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
                vec![Param::N(u64::from(name))],
            )
        };
        let mut detailed_msg = encoded(detail.base(), &numbers);
        // The empty first parameter: its separator alone, after the ID.
        detailed_msg.insert(
            "\u{E001}".len() + format!("{:x}", detail.base()).len(),
            0x1E,
        );
        crate::news_func::testing::Effect::ShowErrorMessage {
            summary_msg: encoded(STR_NEWGRF_BUGGY.base(), &[Param::S(b"corpus.grf")]),
            detailed_msg,
            wl: crate::error::WarningLevel::WL_WARNING.to_underlying(),
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: CompanyID::Invalid.base(),
        }
    }
    /// One corpus case: the expected callback parameters `pairs`, the case's limit and amount,
    /// and its production group of `version`, whose first slots are of cargo `cargo`.
    fn corpus_case(
        pairs: Vec<(u32, u32)>,
        version: u8,
        limit: usize,
        amount: i32,
        cargo: u8,
    ) -> Case {
        // For version 0 the members are the amounts themselves; for versions 1 and 2 they
        // name the registers `production_group` writes.
        let mut subtract_input = [0; INDUSTRY_NUM_INPUTS];
        subtract_input[..3].copy_from_slice(&[0, 1, 2]);
        let mut add_output = [0; INDUSTRY_NUM_OUTPUTS];
        add_output[..3].copy_from_slice(&[3, 4, 5]);
        let mut cargo_input = [CargoType::from_base(0); INDUSTRY_NUM_INPUTS];
        cargo_input[..3].copy_from_slice(&[
            CargoType::from_base(cargo),
            CargoType::from_base(255),
            CargoType::from_base(7),
        ]);
        let mut cargo_output = [CargoType::from_base(0); INDUSTRY_NUM_OUTPUTS];
        cargo_output[..3].copy_from_slice(&[
            CargoType::from_base(cargo),
            CargoType::from_base(255),
            CargoType::from_base(9),
        ]);
        Case {
            pairs,
            calls: 0,
            limit,
            amount,
            again: if limit == 1 { 0 } else { 0x123 },
            group: Box::new(newgrf_spritegroup::IndustryProductionSpriteGroup {
                version,
                num_input: 3,
                subtract_input,
                cargo_input,
                num_output: 3,
                add_output,
                cargo_output,
                again: 6,
                ..newgrf_spritegroup::production_group()
            }),
        }
    }
    /// `IndustryProductionCallback` over the original's complete corpus: each case's group
    /// resolves through the production path, a Rust-built `IndustriesResolverObject` over a
    /// spec whose behaviour and root group the case sets.
    #[test]
    fn production_callback_matches_complete_original_corpus() {
        const COUNTER: u32 = 0x1234_5678;
        let shared = crate::services::Services {
            station_catchment: catchment,
            sprite_groups: production_table,
            ..crate::services::fixture()
        };
        let mut services = services(&shared);
        let resolver = resolver::ResolverServices {
            shared: &raw const shared,
            ..crate::test_tables::INDUSTRY_RESOLVER
        };
        services.resolver = &raw const resolver;
        // The spec's file, named `corpus.grf`.
        let mut file = crate::newgrf::GRFFile::new();
        file.filename = crate::industrytype::NativeVec::from_vec(b"corpus.grf".to_vec());
        let (saved, name) = swap_corpus_spec((
            0,
            (&raw const file).cast(),
            (&raw const ROOT).cast(),
            (&raw const PURCHASE).cast(),
        ));
        corpus_effects(None);
        let oracle = crate::oracle::parse(include_str!("industry/production-oracle.txt"));
        let section = &oracle["I"];
        assert_eq!(section.len(), 4480, "Industry policy case count");
        // Mixed-radix enumeration preserves the complete 4 x 5 x 4 x 4 x 2 x 7
        // input nest, including its exact original order.
        for checked in 0..4480 {
            let version = [0, 1, 2, 255][checked / 1120];
            let level = [0, 4, 16, 128, 255][(checked / 224) % 5];
            let behaviour = [0, 1 << 14, 1 << 15, 3 << 14][(checked / 56) % 4];
            let limit = [0, 1, 3, 65536][(checked / 14) % 4];
            let reason = [0, 1][(checked / 7) % 2];
            let amount = [i32::MIN, -65536, -1, 0, 1, 65536, i32::MAX][checked % 7];
            let line = section.case(checked).expect("missing Industry policy case");
            let tokens: Vec<_> = line.split_whitespace().collect();
            let expected: Vec<u32> = tokens[..10].iter().map(|v| v.parse().unwrap()).collect();
            // The probe drew a counter from `COUNTER`: its value `COUNTER + n` is draw `n`.
            let mut random = Randomizer {
                state: [COUNTER; 2],
            };
            let drawn: [u32; 8] = std::array::from_fn(|_| random.next());
            let pairs: Vec<_> = parameters(&tokens[10..])
                .into_iter()
                .map(|(random, count)| {
                    let index = random.wrapping_sub(COUNTER) as usize;
                    (drawn.get(index).copied().unwrap_or(random), count)
                })
                .collect();
            assert_eq!(pairs.len(), expected[9] as usize);
            let cargo = if amount == i32::MAX {
                254
            } else if amount == i32::MIN {
                64
            } else {
                2
            };
            swap_corpus_spec((
                behaviour,
                (&raw const file).cast(),
                (&raw const ROOT).cast(),
                (&raw const PURCHASE).cast(),
            ));
            CASE.set(Some(corpus_case(pairs, version, limit, amount, cargo)));
            let mut industry = corpus_industry(cargo, level);
            GAME.seed(COUNTER);
            industry_production_callback(&raw mut industry, reason, &services);
            let warning = corpus_warning(version, name, industry.location.tile.base());
            let (errors, dirty) = corpus_effects(Some(&warning));
            let case = CASE.take().expect("a corpus case");
            assert_eq!(
                case.calls,
                case.pairs.len(),
                "case {checked}: truncated callbacks"
            );
            let actual = [
                COUNTER + GAME.taken(),
                errors,
                dirty,
                u32::from(industry.accepted[0].waiting),
                u32::from(industry.accepted[1].waiting),
                u32::from(industry.accepted[2].waiting),
                u32::from(industry.produced[0].waiting),
                u32::from(industry.produced[1].waiting),
                u32::from(industry.produced[2].waiting),
            ];
            assert_eq!(
                actual,
                expected[..9],
                "case {checked} (version {version} level {level} behaviour {behaviour} limit {limit} reason {reason} amount {amount}): state/effects"
            );
        }
        swap_corpus_spec(saved);
    }

    extern "C" fn unused_check(
        expr: *const u8,
        expr_len: usize,
        file: *const u8,
        file_len: usize,
        line: u32,
    ) {
        // SAFETY: Valid UTF-8 slices passed by the assertion macro.
        let (e, f) = unsafe {
            (
                std::str::from_utf8_unchecked(std::slice::from_raw_parts(expr, expr_len)),
                std::str::from_utf8_unchecked(std::slice::from_raw_parts(file, file_len)),
            )
        };
        panic!("unexpected native assertion at {f}:{line}: {e}");
    }

    fn policy_test_services() -> (Services, crate::cargo_registry::TestCargoRegistry) {
        let shared = crate::test_kit::leak(crate::services::Services {
            station_catchment: catchment,
            ..crate::services::fixture()
        });
        CATCHMENT.set(crate::test_kit::leak(crate::station::CatchmentServices {
            shared,
            ..crate::test_tables::CATCHMENT
        }));
        let registry = crate::cargo_registry::TestCargoRegistry::new().spec(
            0,
            crate::cargotype::CargoSpec {
                label: crate::cargo_type::CargoLabel::from_base(u32::from_be_bytes(*b"COAL")),
                ..crate::cargotype::CargoSpec::DEFAULT
            },
        );
        // Register two industries of `CORPUS_TYPE` so the last-industry closure guard is false.
        industry_registry_insert(CORPUS_TYPE, CORPUS_ID);
        industry_registry_insert(CORPUS_TYPE, IndustryID::from_base(CORPUS_ID.base() + 1));
        (services(shared), registry)
    }

    /// `ChangeIndustryProduction` in `EconomyType::ET_FROZEN` returns before reaching the
    /// monthly abandoned-processing closure lottery, whereas `ET_SMOOTH` draws and closes it.
    #[test]
    #[expect(
        unsafe_code,
        reason = "edits the isolated child's spec table and runs change_industry_production"
    )]
    fn frozen_economy_blocks_monthly_abandoned_processing_closure() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        let (services, _registry) = policy_test_services();
        let spec = crate::industrytype::get_industry_spec(CORPUS_TYPE);
        // SAFETY: Isolated child process's own spec table.
        unsafe {
            (*spec).life_type =
                IndustryLifeTypes::from_element(IndustryLifeType::Processing).base();
            (*spec).callback_mask = 0;
            (*spec).behaviour = 0;
        }
        crate::timer_game_common::set_economy_year(
            crate::timer_game_economy::EconomyYear::from_base(10),
        );
        let mut ind = record::fixture::industry(CORPUS_ID);
        ind.r#type = CORPUS_TYPE;
        ind.prod_level = PRODLEVEL_DEFAULT;
        ind.last_prod_year = crate::timer_game_economy::EconomyYear::from_base(0);

        settings_game().economy.r#type.set(EconomyType::ET_FROZEN);
        GAME.set(0, 0);
        change_industry_production(&raw mut ind, &services, true);
        assert_eq!(GAME.taken(), 0);
        assert_eq!(ind.prod_level, PRODLEVEL_DEFAULT);

        // With the same state and draw in smooth economy, the abandoned processing industry closes.
        settings_game().economy.r#type.set(EconomyType::ET_SMOOTH);
        GAME.set(0, 0);
        change_industry_production(&raw mut ind, &services, true);
        assert_eq!(GAME.taken(), 1);
        assert_eq!(ind.prod_level, PRODLEVEL_CLOSURE);
    }

    /// `NoProductionIncrease`, `NoProductionDecrease`, and `NoClosure` each independently block
    /// their smooth-economy transition, and clearing each flag allows that exact transition.
    #[test]
    #[expect(
        unsafe_code,
        reason = "edits the isolated child's spec table and runs change_industry_production"
    )]
    fn control_flags_independently_block_increase_decrease_and_closure() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        let (services, _registry) = policy_test_services();
        let spec = crate::industrytype::get_industry_spec(CORPUS_TYPE);
        // SAFETY: Isolated child process's own spec table.
        unsafe {
            (*spec).life_type =
                IndustryLifeTypes::from_element(IndustryLifeType::Extractive).base();
            (*spec).callback_mask = 0;
            (*spec).behaviour = 0;
        }
        settings_game().economy.r#type.set(EconomyType::ET_SMOOTH);

        let make = |rate: u8, transported: u16, ctlflags: IndustryControlFlags| {
            let mut ind = record::fixture::industry(CORPUS_ID);
            ind.r#type = CORPUS_TYPE;
            ind.prod_level = PRODLEVEL_DEFAULT;
            ind.ctlflags = ctlflags;
            let mut slot = ProducedCargo::new(CargoType::from_base(0));
            slot.rate = rate;
            slot.history[usize::from(LAST_MONTH)].production = 100;
            slot.history[usize::from(LAST_MONTH)].transported = transported;
            ind.produced.push(slot);
            ind
        };

        // NoProductionIncrease alone blocks increase; clearing it allows increase on the same draw.
        let mut blocked = make(
            20,
            90,
            IndustryControlFlags::from_element(IndustryControlFlag::NoProductionIncrease),
        );
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut blocked, &services, true);
        assert_eq!(blocked.produced[0].rate, 20);
        let mut allowed = make(20, 90, IndustryControlFlags::EMPTY);
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut allowed, &services, true);
        assert!(allowed.produced[0].rate > 20);

        // NoProductionDecrease alone blocks decrease; clearing it allows decrease on the same draw.
        let mut blocked = make(
            20,
            0,
            IndustryControlFlags::from_element(IndustryControlFlag::NoProductionDecrease),
        );
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut blocked, &services, true);
        assert_eq!(blocked.produced[0].rate, 20);
        let mut allowed = make(20, 0, IndustryControlFlags::EMPTY);
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut allowed, &services, true);
        assert!(allowed.produced[0].rate < 20);

        // NoClosure alone blocks closure at rate 1; clearing it closes on the exact same draw.
        let mut blocked = make(
            1,
            0,
            IndustryControlFlags::from_element(IndustryControlFlag::NoClosure),
        );
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut blocked, &services, true);
        assert_eq!(blocked.prod_level, PRODLEVEL_DEFAULT);
        let mut allowed = make(1, 0, IndustryControlFlags::EMPTY);
        GAME.set(0x0000_FFFF, 0);
        change_industry_production(&raw mut allowed, &services, true);
        assert_eq!(allowed.prod_level, PRODLEVEL_CLOSURE);
    }

    /// `lifecycle::industry_destruct` clears `PlantFields` farmland owned by the closing
    /// industry while leaving other industries' fields untouched.
    #[test]
    #[expect(
        unsafe_code,
        reason = "edits the isolated child's spec table and runs industry_destruct"
    )]
    fn farm_industry_destruct_clears_only_its_own_fields() {
        extern "C" fn water_fixture() -> *const crate::water::WaterServices {
            static WATER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            *WATER.get_or_init(|| {
                ptr::from_ref(crate::test_kit::leak(crate::water::fixture())) as usize
            }) as *const crate::water::WaterServices
        }
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        crate::news_func::testing::take();
        crate::window_func::testing::take();
        let map = crate::map_func::fixture::TestMap::new(6, 6);
        let vehicles = crate::test_kit::TestVehicles::new();
        let mut shared = *map.shared();
        shared.water_services = water_fixture;
        shared.vehicle_pool = vehicles.slot();
        let services = services(crate::test_kit::leak(shared));
        let spec = crate::industrytype::get_industry_spec(CORPUS_TYPE);
        // SAFETY: Isolated child process's own spec table.
        unsafe {
            (*spec).behaviour =
                IndustryBehaviours::from_element(IndustryBehaviour::PlantFields).base();
        }
        let mut ind = record::fixture::industry(CORPUS_ID);
        ind.r#type = CORPUS_TYPE;
        ind.location = TileArea {
            tile: TileIndex::from_base(20 * 64 + 20),
            w: 1,
            h: 1,
        };
        let own_field = TileIndex::from_base(22 * 64 + 22);
        let other_field = TileIndex::from_base(22 * 64 + 24);
        let other_id = IndustryID::from_base(99);
        map.with_world(|w| {
            for (tile, owner_id) in [(own_field, CORPUS_ID), (other_field, other_id)] {
                w.make_clear(tile, crate::clear_map::ClearGround::CLEAR_FIELDS, 3);
                w.set_industry_index_of_field(tile, owner_id);
            }
        });
        // SAFETY: Live test industry and fixture tables in isolated child process.
        unsafe { lifecycle::industry_destruct(&raw mut ind, &services) };
        map.with_world(|w| {
            assert_eq!(
                crate::clear_map::ClearTile::new(w, own_field)
                    .field()
                    .get_industry_index_of_field(),
                IndustryID::Invalid
            );
            assert_eq!(
                crate::clear_map::ClearTile::new(w, other_field)
                    .field()
                    .get_industry_index_of_field(),
                other_id
            );
        });
    }
}
