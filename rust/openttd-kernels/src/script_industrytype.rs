/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all industry-type related functions (`script/api/script_industrytype.cpp`),
//! except `ScriptIndustryType::GetName`, which returns its native string to the VM.
//!
//! Contract: the script API runs under the game-state mutex. The specifications are elements of
//! the process-wide `_industry_specs`, which only a reset or a `NewGRF` load changes, so a
//! specification's fields are read in place and no reference to one is kept across a callback.

use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::industry::resolver::get_industry_probability_callback;
use crate::industry::transaction::CmdBuildIndustry;
use crate::industry::{self, industry_services};
use crate::industry_type::IndustryType;
use crate::industrytype::{
    self, IndustryBehaviour, IndustryLifeTypes, IndustrySpec, get_industry_spec,
};
use crate::landscape_type::LandscapeType;
use crate::math::is_inside_bs;
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::override_manager;
use crate::script_base;
use crate::script_companymode;
use crate::script_error::{enforce_deity_or_company_mode_valid, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_map::is_valid_tile;
use crate::script_object::CommandPlan;
use crate::tile_type::TileIndex;

/// `ScriptIndustryType::SpecialIndustryType::INDUSTRYTYPE_UNKNOWN`: unknown/unspecific
/// industrytype. (Usable for `ScriptRail::BuildNewGRFRailStation()`)
pub(crate) const INDUSTRYTYPE_UNKNOWN: IndustryType = IndustryType::from_base(0xFE);
/// `ScriptIndustryType::SpecialIndustryType::INDUSTRYTYPE_TOWN`: no industry, but town.
/// (Usable for `ScriptRail::BuildNewGRFRailStation()`)
pub(crate) const INDUSTRYTYPE_TOWN: IndustryType = IndustryType::from_base(0xFF);

/// What `read` reads of the specification of an industry type below `NUM_INDUSTRYTYPES`.
#[expect(
    unsafe_code,
    reason = "a short borrow of the process-wide specification"
)]
fn read_spec<T>(industry_type: IndustryType, read: impl FnOnce(&IndustrySpec) -> T) -> T {
    // SAFETY: The module's contract; `read` calls nothing that changes a specification.
    read(unsafe { &*get_industry_spec(industry_type) })
}

/// `ScriptIndustryType::IsValidIndustryType`: checks whether the given industry-type is valid.
pub(crate) fn is_valid_industry_type(industry_type: IndustryType) -> bool {
    if industry_type >= IndustryType::NUM_INDUSTRYTYPES {
        return false;
    }

    read_spec(industry_type, |spec| spec.enabled)
}

/// `::IsRawIndustry(::GetIndustrySpec(industry_type))`.
fn is_raw_spec(industry_type: IndustryType) -> bool {
    industry::is_raw_industry(IndustryLifeTypes::from_base(read_spec(
        industry_type,
        |spec| spec.life_type,
    )))
}

/// `ScriptIndustryType::IsRawIndustry`: is this industry type a raw industry?
pub(crate) fn is_raw_industry(industry_type: IndustryType) -> bool {
    is_valid_industry_type(industry_type) && is_raw_spec(industry_type)
}

/// `ScriptIndustryType::IsProcessingIndustry`: is this industry type a processing industry?
pub(crate) fn is_processing_industry(industry_type: IndustryType) -> bool {
    if !is_valid_industry_type(industry_type) {
        return false;
    }

    let life_type = read_spec(industry_type, |spec| spec.life_type);
    industry::is_processing_industry(
        IndustryLifeTypes::from_base(life_type),
        industrytype::behaviour(get_industry_spec(industry_type)),
    )
}

/// Whether the specification of a valid industry type has a behaviour; false for an invalid
/// type.
fn has_behaviour(industry_type: IndustryType, behaviour: IndustryBehaviour) -> bool {
    is_valid_industry_type(industry_type)
        && industrytype::behaviour(get_industry_spec(industry_type)).test(behaviour)
}

/// `ScriptIndustryType::ProductionCanIncrease`: can the production of this industry increase?
pub(crate) fn production_can_increase(s: &Services, industry_type: IndustryType) -> bool {
    if !is_valid_industry_type(industry_type) {
        return false;
    }

    if s.command.shared.settings().landscape() != LandscapeType::Temperate {
        return true;
    }
    !has_behaviour(industry_type, IndustryBehaviour::DontIncrProd)
}

/// `ScriptIndustryType::GetConstructionCost`: get the cost for building this industry-type.
pub(crate) fn get_construction_cost(s: &Services, industry_type: IndustryType) -> i64 {
    let settings = s.command.shared.settings();
    if !is_valid_industry_type(industry_type) {
        return -1;
    }
    if is_raw_spec(industry_type) && settings.raw_industry_construction() == 0 {
        return -1;
    }

    let (cost_multiplier, life_type) =
        read_spec(industry_type, |spec| (spec.cost_multiplier, spec.life_type));
    industry::get_construction_cost(
        cost_multiplier,
        IndustryLifeTypes::from_base(life_type),
        settings.raw_industry_construction(),
    )
}

/// The loop of `GetProducedCargo` and `GetAcceptedCargo`: add each valid cargo of a
/// specification's array to the list.
fn add_cargoes(list: &mut List, cargoes: impl IntoIterator<Item = u8>) {
    for cargo in cargoes {
        if is_valid_cargo_type(CargoType::from_base(cargo)) {
            list.add_item(i64::from(cargo), 0);
        }
    }
}

/// `ScriptIndustryType::GetProducedCargo`: get a list of `CargoType` possible produced by this
/// industry-type. The native wrapper allocates the list of a valid type.
pub(crate) fn get_produced_cargo(list: &mut List, industry_type: IndustryType) {
    add_cargoes(list, read_spec(industry_type, |ins| ins.produced_cargo));
}

/// `ScriptIndustryType::GetAcceptedCargo`: get a list of `CargoType` accepted by this
/// industry-type. The native wrapper allocates the list of a valid type.
pub(crate) fn get_accepted_cargo(list: &mut List, industry_type: IndustryType) {
    add_cargoes(list, read_spec(industry_type, |ins| ins.accepts_cargo));
}

/// `::GetIndustryProbabilityCallback(industry_type, ..., 1)` for a deity's or a company's
/// creation of the industry.
fn probability(industry_type: IndustryType, deity: bool) -> u32 {
    let creation_type = if deity {
        IndustryAvailabilityCallType::IACT_RANDOMCREATION
    } else {
        IndustryAvailabilityCallType::IACT_USERCREATION
    };
    get_industry_probability_callback(
        industry_type,
        creation_type,
        1,
        industry_services().resolver(),
    )
}

/// `ScriptIndustryType::CanBuildIndustry`: can you build this type of industry?
pub(crate) fn can_build_industry(s: &Services, industry_type: IndustryType) -> bool {
    if !is_valid_industry_type(industry_type) {
        return false;
    }

    let deity = script_companymode::is_deity();
    if probability(industry_type, deity) == 0 {
        return false;
    }
    if deity {
        return true;
    }
    if !is_raw_spec(industry_type) {
        return true;
    }

    /* raw_industry_construction == 1 means "Build as other industries" */
    s.command.shared.settings().raw_industry_construction() == 1
}

/// `ScriptIndustryType::CanProspectIndustry`: can you prospect this type of industry?
pub(crate) fn can_prospect_industry(s: &Services, industry_type: IndustryType) -> bool {
    if !is_valid_industry_type(industry_type) {
        return false;
    }

    let deity = script_companymode::is_deity();
    if !deity && !is_raw_spec(industry_type) {
        return false;
    }
    if probability(industry_type, deity) == 0 {
        return false;
    }

    /* raw_industry_construction == 2 means "prospect" */
    deity || s.command.shared.settings().raw_industry_construction() == 2
}

/// `ScriptIndustryType::BuildIndustry`: builds an industry of the specified type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ScriptIndustryType::BuildIndustry's (uint32_t)layouts.size()"
)]
pub(crate) fn build_industry(
    s: &Services,
    industry_type: IndustryType,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(can_build_industry(s, industry_type)) {
        return false;
    }
    if !enforce_precondition(is_valid_tile(&script_host::world(s), tile)) {
        return false;
    }

    let seed = script_base::rand();
    let layout_index =
        script_base::rand_range(read_spec(industry_type, |spec| spec.layouts.len() as u32));
    plan.write(&CmdBuildIndustry {
        tile,
        it: industry_type,
        first_layout: layout_index,
        fund: true,
        seed,
    });
    true
}

/// `ScriptIndustryType::ProspectIndustry`: prospects an industry of this type. Prospect
/// industries: random location.
pub(crate) fn prospect_industry(
    s: &Services,
    industry_type: IndustryType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(can_prospect_industry(s, industry_type)) {
        return false;
    }

    let seed = script_base::rand();
    plan.write(&CmdBuildIndustry {
        tile: TileIndex::from_base(0),
        it: industry_type,
        first_layout: 0,
        fund: false,
        seed,
    });
    true
}

/// `ScriptIndustryType::IsBuiltOnWater`: is this type of industry built on water.
pub(crate) fn is_built_on_water(industry_type: IndustryType) -> bool {
    has_behaviour(industry_type, IndustryBehaviour::BuiltOnWater)
}

/// `ScriptIndustryType::HasHeliport`: does this type of industry have a heliport?
pub(crate) fn has_heliport(industry_type: IndustryType) -> bool {
    has_behaviour(industry_type, IndustryBehaviour::AIAirShipRoutes)
}

/// `ScriptIndustryType::HasDock`: does this type of industry have a dock?
pub(crate) fn has_dock(industry_type: IndustryType) -> bool {
    has_behaviour(industry_type, IndustryBehaviour::AIAirShipRoutes)
}

/// `ScriptIndustryType::ResolveNewGRFID`: get a specific industry-type from a grf.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptIndustryType::ResolveNewGRFID narrows the checked local id, GB(grfid, 0, 32) and GetID's uint16_t"
)]
#[expect(unsafe_code, reason = "reads the process-wide override manager")]
pub(crate) fn resolve_new_grf_id(grfid: i64, grf_local_id: i64) -> IndustryType {
    if !enforce_precondition(is_inside_bs(
        grf_local_id as usize,
        0x00,
        usize::from(IndustryType::NUM_INDUSTRYTYPES_PER_GRF.base()),
    )) {
        return IndustryType::IT_INVALID;
    }

    let grfid = (grfid as u32).swap_bytes(); // Match people's expectations.
    // SAFETY: The module's contract serializes the manager; the borrow ends with the lookup.
    let id =
        unsafe { (*override_manager::industry_mngr()).industry_get_id(grf_local_id as u16, grfid) };
    IndustryType::from_base(id as u8)
}

/// `ScriptIndustryType::IsValidIndustryType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_is_valid_industry_type(
    industry_type: IndustryType,
) -> u8 {
    u8::from(is_valid_industry_type(industry_type))
}

/// `ScriptIndustryType::IsRawIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_is_raw_industry(
    industry_type: IndustryType,
) -> u8 {
    u8::from(is_raw_industry(industry_type))
}

/// `ScriptIndustryType::IsProcessingIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_is_processing_industry(
    industry_type: IndustryType,
) -> u8 {
    u8::from(is_processing_industry(industry_type))
}

/// `ScriptIndustryType::ProductionCanIncrease`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_production_can_increase(
    s: &Services,
    industry_type: IndustryType,
) -> u8 {
    u8::from(production_can_increase(s, industry_type))
}

/// `ScriptIndustryType::GetConstructionCost`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_get_construction_cost(
    s: &Services,
    industry_type: IndustryType,
) -> i64 {
    get_construction_cost(s, industry_type)
}

/// `ScriptIndustryType::CanBuildIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_can_build_industry(
    s: &Services,
    industry_type: IndustryType,
) -> u8 {
    u8::from(can_build_industry(s, industry_type))
}

/// `ScriptIndustryType::CanProspectIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_can_prospect_industry(
    s: &Services,
    industry_type: IndustryType,
) -> u8 {
    u8::from(can_prospect_industry(s, industry_type))
}

/// `ScriptIndustryType::BuildIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_build_industry(
    plan: &mut CommandPlan,
    s: &Services,
    industry_type: IndustryType,
    tile: TileIndex,
) -> u8 {
    u8::from(build_industry(s, industry_type, tile, plan))
}

/// `ScriptIndustryType::ProspectIndustry`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_prospect_industry(
    plan: &mut CommandPlan,
    s: &Services,
    industry_type: IndustryType,
) -> u8 {
    u8::from(prospect_industry(s, industry_type, plan))
}

/// `ScriptIndustryType::IsBuiltOnWater`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_is_built_on_water(
    industry_type: IndustryType,
) -> u8 {
    u8::from(is_built_on_water(industry_type))
}

/// `ScriptIndustryType::HasHeliport`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_has_heliport(industry_type: IndustryType) -> u8 {
    u8::from(has_heliport(industry_type))
}

/// `ScriptIndustryType::HasDock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_has_dock(industry_type: IndustryType) -> u8 {
    u8::from(has_dock(industry_type))
}

/// `ScriptIndustryType::ResolveNewGRFID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_resolve_new_grf_id(
    grfid: i64,
    grf_local_id: i64,
) -> IndustryType {
    resolve_new_grf_id(grfid, grf_local_id)
}

/// `ScriptIndustryType::GetProducedCargo`.
///
/// # Safety
/// `owner` is the live list the wrapper allocated.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industrytype_get_produced_cargo(
    owner: *mut List,
    industry_type: IndustryType,
) {
    // SAFETY: This function's contract.
    get_produced_cargo(unsafe { &mut *owner }, industry_type);
}

/// `ScriptIndustryType::GetAcceptedCargo`.
///
/// # Safety
/// `owner` is the live list the wrapper allocated.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industrytype_get_accepted_cargo(
    owner: *mut List,
    industry_type: IndustryType,
) {
    // SAFETY: This function's contract.
    get_accepted_cargo(unsafe { &mut *owner }, industry_type);
}
