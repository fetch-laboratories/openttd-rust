/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Industry servicing, news policy and specification arithmetic. Native news operations
//! retain formatting and publication. Industries, orders and specs remain live under the
//! game-state mutex; every borrow of an industry ends before a resolver or presentation call.
use super::{
    AcceptedHistory, Builder, INDUSTRY_POOL, Industry, ProducedHistory, Services, produced,
    produced_count,
};
use crate::base_station_base::{BaseStation, Station};
use crate::cargo_type::{CargoLabel, CargoType, is_valid_cargo_type};
use crate::company_type::CompanyID;
use crate::economy_type::{EconomyType, Price};
use crate::industrytype::{
    IndustryBehaviour, IndustryBehaviours, IndustryLifeType, IndustryLifeTypes,
};
use crate::newgrf_callbacks::{IndustryCallbackMask, IndustryCallbackMasks};
use crate::news_func::add_industry_news_item;
use crate::news_type::NewsType;
use crate::order_type::{OrderType, OrderUnloadType};
use crate::script_event_types::ScriptEvent;
use crate::services_assert::native_check;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{STR_LAST_STRINGID, STR_TOWN_NAME};
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle_type::VehicleType;

/// The result of `WhoCanServiceIndustry`: 0 if nobody can service the industry, 2 if the
/// local company can service the industry, and 1 otherwise (only competitors can service the
/// industry).
#[derive(Clone, Copy)]
pub enum Servicing {
    Nobody,
    Other,
    Company,
}
/// Original `CanCargoServiceIndustry`: can the given cargo type be accepted or produced
/// by the industry?
fn can_cargo_service_industry(
    cargo: CargoType,
    ind: *mut Industry,
    s: &Services,
    c_accepts: &mut bool,
    c_produces: &mut bool,
) {
    if !is_valid_cargo_type(cargo) {
        return;
    }
    // Check for acceptance of cargo
    if unsafe { super::get_cargo_accepted(ind, cargo).is_some() }
        // SAFETY: The caller's contract: live tables and a live industry, to which no reference
        // is held.
        && !unsafe { super::resolver::industry_temporarily_refuses_cargo(ind, cargo, &*s.resolver) }
    {
        *c_accepts = true;
    }
    // Check for produced cargo
    if unsafe { super::get_cargo_produced(ind, cargo).is_some() } {
        *c_produces = true;
    }
}
/// Original `WhoCanServiceIndustry`: compute who can service the industry.
///
/// Here, 'can service' means that they have trains and stations close enough
/// to the industry with the right cargo type and the right orders (ie has the
/// technical means).
pub(super) fn servicing(ind: *mut Industry, s: &Services) -> Servicing {
    if unsafe { (*super::stations_near(ind)).entries().is_empty() } {
        return Servicing::Nobody; // No stations found at all => nobody services
    }
    let shared = s.shared();
    let commands = unsafe { &*(shared.station_commands)() };
    let vehicles = unsafe { &*commands.vehicle };
    let grf = unsafe { &*(vehicles.newgrf)() };
    // SAFETY: The station-command table binds `airport_runtime` to the process-lifetime
    // airport table (`station_command_services.hpp`).
    let airports = unsafe { &*commands.airport_runtime };
    let local_company = || CompanyID::from_base((shared.local_company)());
    let mut result = Servicing::Nobody;
    let mut from = 0;
    while let Some(v) = (shared.vehicle_next)(from) {
        from = v.index(grf).base().wrapping_add(1);
        // Is it worthwhile to try this vehicle?
        if v.owner() != local_company() && !matches!(result, Servicing::Nobody) {
            continue;
        }
        // Check whether it accepts the right kind of cargo
        let mut c_accepts = false;
        let mut c_produces = false;
        match v.r#type() {
            VehicleType::VEH_TRAIN if v.is_front_engine() => {
                let mut part = Some(v);
                while let Some(u) = part {
                    can_cargo_service_industry(
                        u.cargo_type(),
                        ind,
                        s,
                        &mut c_accepts,
                        &mut c_produces,
                    );
                    part = (u).next();
                }
            }
            VehicleType::VEH_ROAD | VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {
                can_cargo_service_industry(v.cargo_type(), ind, s, &mut c_accepts, &mut c_produces);
            }
            _ => continue,
        }
        if !c_accepts && !c_produces {
            continue; // Wrong cargo
        }
        // Check orders of the vehicle.
        // We cannot check the first of shared orders only, since the first vehicle in such a chain
        // may have a different cargo type.
        let Some(list) = crate::orders::orders(v) else {
            continue;
        };
        for index in 0..list.len() {
            let o = list.order(index).view();
            if o.get_type() == OrderType::OT_GOTO_STATION
                && o.unload_type() != OrderUnloadType::Transfer
            {
                // Vehicle visits a station to load or unload
                let st = Station::get(airports.shared(), o.get_destination().to_station_id())
                    .cast::<BaseStation>();
                native_check!(!st.is_null());
                // Same cargo produced by industry is dropped here => not serviced by vehicle v
                if o.unload_type() == OrderUnloadType::Unload && !c_accepts {
                    break;
                }
                if unsafe {
                    (*super::stations_near(ind))
                        .entries()
                        .iter()
                        .any(|entry| entry.station == st)
                } {
                    if v.owner() == local_company() {
                        return Servicing::Company; // Company services industry
                    }
                    result = Servicing::Other; // Competitor services industry
                }
            }
        }
    }
    result
}
/// `Industry::GetRandom`: return a random valid industry, or `None` when there is none.
#[allow(
    clippy::cast_possible_truncation,
    reason = "Industry::GetRandom keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn random_industry(s: &Services) -> Option<*mut Industry> {
    let count = INDUSTRY_POOL.num_items();
    if count == 0 {
        return None;
    }
    let num = s.shared().random_range(u32::from(count as u16));
    // Make sure we have a valid industry
    INDUSTRY_POOL.iter().nth(num as usize)
}
/// Original `GetCurrentTotalNumberOfIndustries`: get total number of industries existing in
/// the game.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetCurrentTotalNumberOfIndustries keeps the original's implicit C++ integer conversions"
)]
pub(super) fn total(builder: *const Builder) -> u32 {
    unsafe {
        (*builder).registry.iter().fold(0u32, |total, kinds| {
            total.wrapping_add(u32::from(kinds.len() as u16))
        })
    }
}
/// Original `IsTileForestIndustry`: check whether the tile is a forest.
pub(crate) fn is_tile_forest_industry(tile: TileIndex, s: &Services) -> bool {
    let shared = s.shared();
    let world = crate::map_func::World::new(shared);
    // Check for industry tile
    if world.types.read(tile) != TileType::MP_INDUSTRY {
        return false;
    }
    let ind = super::get_by_tile(&world.types, tile);
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    let spec = crate::industrytype::get_industry_spec(unsafe { (*ind).r#type });
    // Check for organic industry (i.e. not processing or extractive)
    if !IndustryLifeTypes::from_base(unsafe { (*spec).life_type }).test(IndustryLifeType::Organic) {
        return false;
    }
    // Check for wood production
    (0..produced_count(ind)).any(|slot| {
        // SAFETY: A live slot of a live industry, under the game-state mutex; one field-sized
        // load.
        let cargo = unsafe { (*produced(ind, slot)).cargo };
        is_valid_cargo_type(cargo)
            && crate::cargotype::cargo_spec_get(crate::cargo_registry::services(), cargo).label()
                == CargoLabel::CT_WOOD
    })
}
/// # Safety
/// Live world map, pool and static native table under the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_forest_abi(tile: u32, s: *const Services) -> u8 {
    u8::from(is_tile_forest_industry(
        TileIndex::from_base(tile),
        unsafe { &*s },
    ))
}
/// Original `AdvertiseIndustryOpening`: the news item and script events announcing a new
/// industry.
pub(super) fn advertise(ind: *mut Industry, s: &Services) {
    let ind_spc = super::spec_of(ind);
    let index = super::industry_index(ind);
    let (text, name) = unsafe { ((*ind_spc).new_industry_text, (*ind_spc).name) };
    let town = Integer(u64::from(super::town_index(ind, s).base()));
    let headline = if StringID::from_base(text) > STR_LAST_STRINGID {
        get_encoded_string(
            StringID::from_base(text),
            &[
                Integer(u64::from(name)),
                Integer(u64::from(STR_TOWN_NAME.base())),
                town,
            ],
        )
    } else {
        get_encoded_string(StringID::from_base(text), &[Integer(u64::from(name)), town])
    };
    add_industry_news_item(&headline, NewsType::IndustryOpen, index);
    crate::ai::broadcast_new_event(&ScriptEvent::industry_open(index), CompanyID::Invalid);
    crate::game::new_event(&ScriptEvent::industry_open(index));
}
/// `IndustrySpec::IsRawIndustry`: is an industry with the spec a raw industry?
pub(crate) const fn is_raw_industry(life_type: IndustryLifeTypes) -> bool {
    life_type.any(
        IndustryLifeTypes::from_element(IndustryLifeType::Extractive)
            .with(IndustryLifeTypes::from_element(IndustryLifeType::Organic)),
    )
}
/// `IndustrySpec::IsProcessingIndustry`: is an industry with the spec a processing
/// industry?
pub(crate) const fn is_processing_industry(
    life_type: IndustryLifeTypes,
    behaviour: IndustryBehaviours,
) -> bool {
    // Lumber mills are neither raw nor processing
    life_type.test(IndustryLifeType::Processing) && !behaviour.test(IndustryBehaviour::CutTrees)
}
/// `IndustrySpec::UsesOriginalEconomy`: determines whether this industrytype uses
/// standard/newgrf production changes.
pub(crate) const fn uses_original_economy(
    callback_mask: IndustryCallbackMasks,
    economy_type: EconomyType,
) -> bool {
    matches!(economy_type, EconomyType::ET_ORIGINAL)
        || callback_mask.any(
            // production callbacks
            IndustryCallbackMasks::from_element(IndustryCallbackMask::Production256Ticks)
                .with(IndustryCallbackMasks::from_element(
                    IndustryCallbackMask::ProductionCargoArrival,
                ))
                // production change callbacks
                .with(IndustryCallbackMasks::from_element(
                    IndustryCallbackMask::MonthlyProdChange,
                ))
                .with(IndustryCallbackMasks::from_element(
                    IndustryCallbackMask::ProductionChange,
                ))
                .with(IndustryCallbackMasks::from_element(
                    IndustryCallbackMask::ProdChangeBuild,
                )),
        )
}
/// `IndustrySpec::GetConstructionCost`: get the cost for constructing this industry, under
/// the `raw_industry_construction` setting.
pub(crate) fn get_construction_cost(
    cost_multiplier: u8,
    life_type: IndustryLifeTypes,
    raw_industry_construction: u8,
) -> i64 {
    // Building raw industries like secondary uses different price base
    let price = if raw_industry_construction == 1 && is_raw_industry(life_type) {
        Price::PR_BUILD_INDUSTRY_RAW
    } else {
        Price::PR_BUILD_INDUSTRY
    };
    crate::company::price(price).saturating_mul(i64::from(cost_multiplier)) >> 8
}
/// `IndustrySpec::GetRemovalCost`: get the cost for removing this industry.
/// Take note that the cost will always be zero for non-grf industries.
/// Only if the grf author did specified a cost will it be applicable.
#[allow(
    clippy::cast_possible_wrap,
    reason = "IndustrySpec::GetRemovalCost keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn removal_cost(removal_cost_multiplier: u32) -> i64 {
    // OverflowSafeInt::operator*= takes int, including the unsigned multiplier conversion.
    crate::company::price(Price::PR_CLEAR_INDUSTRY)
        .saturating_mul(i64::from(removal_cost_multiplier as i32))
        >> 8
}
/// `ClampTo<uint16_t>(total / std::size(history))` of one field, its values summed as `uint32_t`.
#[expect(
    clippy::cast_possible_wrap,
    reason = "SumHistory keeps the original's implicit C++ integer conversions"
)]
fn average(values: impl ExactSizeIterator<Item = u16>) -> u16 {
    let count = values.len();
    let total = values.fold(0u32, |sum, value| sum.wrapping_add(u32::from(value)));
    crate::math::clamp_to_u16((total as usize / count) as i64)
}
/// `SumHistory<Industry::ProducedHistory>`.
impl crate::history::HistoryElement for ProducedHistory {
    fn sum_history(history: &[Self]) -> Self {
        Self {
            production: average(history.iter().map(|h| h.production)),
            transported: average(history.iter().map(|h| h.transported)),
        }
    }
}
/// `SumHistory<Industry::AcceptedHistory>`.
impl crate::history::HistoryElement for AcceptedHistory {
    fn sum_history(history: &[Self]) -> Self {
        Self {
            accepted: average(history.iter().map(|h| h.accepted)),
            waiting: average(history.iter().map(|h| h.waiting)),
        }
    }
}
