/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Initial industry probability, forced placement and weighted traversal, with scratch arrays
//! on the invocation stack. Only progress cancellation returns early, to a native stack
//! exception frame.
use super::{Builder, Services, TYPES, place_industry};
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::industry_type::{IndustryID, IndustryType};
use crate::industrytype::{self, CheckProc, IndustryBehaviour, IndustryBehaviours};
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::services_assert::native_assert;
use crate::settings_type::IndustryDensity;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::{
    STR_ERROR_NO_SUITABLE_PLACES_FOR_INDUSTRIES,
    STR_ERROR_NO_SUITABLE_PLACES_FOR_INDUSTRIES_EXPLANATION,
};

pub use crate::industrytype::IndustrySpec as SpecHandle;
#[repr(C)]
pub struct GenerationContext {
    _private: [u8; 0],
}
#[repr(C)]
pub struct GenerationServices {
    pub environment: crate::services::EnvironmentServices,
    pub scale_by_land_proportion: unsafe extern "C" fn(u32) -> u32,
    pub set_progress: unsafe extern "C" fn(*mut GenerationContext, bool, u32) -> bool,
    pub increase_progress: unsafe extern "C" fn(*mut GenerationContext, bool) -> bool,
}
/// Original `GetScaledIndustryGenerationProbability`: compute the appearance probability for
/// an industry during map creation. `water` selects land-based or water-based industry
/// types, or both when `None`; `force_at_least_one` returns whether at least one instance
/// should be forced on map creation.
fn get_scaled_industry_generation_probability(
    it: IndustryType,
    water: Option<bool>,
    force_at_least_one: &mut bool,
    s: &Services,
    g: &GenerationServices,
) -> u32 {
    let ind_spc = industrytype::get_industry_spec(it);
    let behaviour = water.map(|_| IndustryBehaviours::from_base(unsafe { (*ind_spc).behaviour }));
    if water.is_some_and(|water| {
        (behaviour
            .unwrap_or(IndustryBehaviours::EMPTY)
            .test(IndustryBehaviour::BuiltOnWater))
            != water
    }) {
        return 0; // The original leaves `force_at_least_one` untouched here.
    }
    let (enabled, layouts) = unsafe { ((*ind_spc).enabled, !(*ind_spc).layouts.is_empty()) };
    let landscape = s.shared().settings().landscape();
    let chance = unsafe { (*ind_spc).appear_creation[usize::from(landscape.to_underlying())] };
    if !enabled
        || !layouts
        || (!(g.environment.editor)() && s.industry_density() == IndustryDensity::ID_FUND_ONLY)
    {
        *force_at_least_one = false;
        return 0;
    }
    let chance = unsafe {
        super::resolver::get_industry_probability_callback(
            it,
            IndustryAvailabilityCallType::IACT_MAPGENERATION,
            u32::from(chance),
            &*s.resolver,
        )
    };
    if chance == 0 {
        *force_at_least_one = false;
        return 0;
    }
    let chance = chance.wrapping_mul(16); // to increase precision
    // We want industries appearing at coast to appear less often on bigger maps, as length of coast increases slower than map area.
    // For simplicity we scale in both cases, though scaling the probabilities of all industries has no effect.
    let chance = if matches!(
        CheckProc::from_underlying(unsafe { (*ind_spc).check_proc }),
        CheckProc::CHECK_REFINERY | CheckProc::CHECK_OIL_RIG
    ) {
        let world = crate::map_func::World::new(s.shared());
        world.dimensions.scale_by_size_1d(world.size_y(), chance)
    } else {
        s.scale_by_map_size(chance)
    };
    *force_at_least_one = chance > 0
        && !behaviour
            .unwrap_or_else(|| IndustryBehaviours::from_base(unsafe { (*ind_spc).behaviour }))
            .test(IndustryBehaviour::NoBuildMapCreation)
        && !(g.environment.editor)();
    chance
}
/// Original `IndustryGenerationProbabilities`.
struct IndustryGenerationProbabilities {
    probs: [u32; TYPES],
    force_one: [bool; TYPES],
    total: u64,
    num_forced: u32,
}
/// Original `GetScaledProbabilities`: get scaled industry generation probabilities, of land
/// or water industries.
fn get_scaled_probabilities(
    water: bool,
    s: &Services,
    g: &GenerationServices,
) -> IndustryGenerationProbabilities {
    let mut p = IndustryGenerationProbabilities {
        probs: [0; TYPES],
        force_one: [false; TYPES],
        total: 0,
        num_forced: 0,
    };
    for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
        let index = usize::from(it);
        p.probs[index] = get_scaled_industry_generation_probability(
            IndustryType::from_base(it),
            Some(water),
            &mut p.force_one[index],
            s,
            g,
        );
        p.total = p.total.wrapping_add(u64::from(p.probs[index]));
        if p.force_one[index] {
            p.num_forced = p.num_forced.wrapping_add(1);
        }
    }
    p
}
/// Original `GetNumberOfIndustries`: get wanted number of industries on the map.
fn get_number_of_industries(s: &Services, g: &GenerationServices) -> u32 {
    // Number of industries on a 256x256 map.
    const NUMOF_INDUSTRY_TABLE: [u16; IndustryDensity::ID_END.to_underlying() as usize] = [
        0,  // none
        0,  // minimal
        10, // very low
        25, // low
        55, // normal
        80, // high
        0,  // custom
    ];
    let difficulty = if (g.environment.editor)() {
        IndustryDensity::ID_VERY_LOW
    } else {
        s.industry_density()
    };
    if difficulty == IndustryDensity::ID_CUSTOM {
        u32::from(s.custom_industry_number()).min(u32::from(IndustryID::End.base()))
    } else {
        s.scale_by_map_size(u32::from(
            NUMOF_INDUSTRY_TABLE[usize::from(difficulty.to_underlying())],
        ))
        .min(u32::from(IndustryID::End.base()))
    }
}
/// Original `PlaceInitialIndustry`: try to build a industry on the map. `try_hard` tries very
/// hard to find a place (used to place at least one industry per type).
fn place_initial_industry(
    r#type: IndustryType,
    water: bool,
    try_hard: bool,
    builder: *mut Builder,
    context: *mut GenerationContext,
    s: &Services,
    g: &GenerationServices,
) -> bool {
    let cur_company = unsafe { (s.company_none)() };
    if !unsafe { (g.increase_progress)(context, water) } {
        // Native Backup<CompanyID> would restore during cancellation unwinding.
        unsafe { (s.restore_company)(cur_company) };
        return false;
    }
    place_industry(
        r#type,
        IndustryAvailabilityCallType::IACT_MAPGENERATION,
        try_hard,
        builder,
        s,
    );
    unsafe { (s.restore_company)(cur_company) };
    true
}
/// # Safety
/// As `generate_industries`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_generate_abi(
    builder: *mut Builder,
    context: *mut GenerationContext,
    s: *const Services,
    g: *const GenerationServices,
) -> u8 {
    u8::from(unsafe { generate_industries(builder, context, &*s, &*g) })
}
/// Original `GenerateIndustries`: this function will create random industries during game
/// creation. It will scale the amount of industries by mapsize and difficulty level.
///
/// # Safety
/// Live builder and call-scoped native cancellation frame. Tables remain valid;
/// cancellation callbacks catch only the named ordinary generation abort signal.
// Keep the wanted-number services inside the source nonzero-total branch.
#[allow(clippy::manual_checked_ops)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "GenerateIndustries keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn generate_industries(
    builder: *mut Builder,
    context: *mut GenerationContext,
    s: &Services,
    g: &GenerationServices,
) -> bool {
    if !(g.environment.editor)() && s.industry_density() == IndustryDensity::ID_FUND_ONLY {
        return true; // No industries in the game.
    }
    // Get the probabilities for all industries. This is done first as we need the total of
    // both land and water for scaling later.
    let lprob = get_scaled_probabilities(false, s, g);
    let wprob = get_scaled_probabilities(true, s, g);
    // Run generation twice, for land and water industries in turn.
    for (water, p) in [(false, &lprob), (true, &wprob)] {
        // Total number of industries scaled by land/water proportion.
        let mut total_amount = 0;
        let total = lprob.total.wrapping_add(wprob.total);
        if total > 0 {
            total_amount = (p
                .total
                .wrapping_mul(u64::from(get_number_of_industries(s, g)))
                / total) as u32;
        }
        // Scale land-based industries to the land proportion, unless the player has set a custom industry count.
        if !water && s.industry_density() != IndustryDensity::ID_CUSTOM {
            total_amount = unsafe { (g.scale_by_land_proportion)(total_amount) };
        }
        // Ensure that forced industries are generated even if the scaled amounts are too low.
        if p.total == 0 || total_amount < p.num_forced {
            // Only place the forced ones
            total_amount = p.num_forced;
        }
        if !unsafe { (g.set_progress)(context, water, total_amount) } {
            return false;
        }
        // Try to build one industry per type independent of any probabilities
        for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
            if p.force_one[usize::from(it)] {
                native_assert!(s.assertions() => total_amount > 0);
                total_amount = total_amount.wrapping_sub(1);
                if !place_initial_industry(
                    IndustryType::from_base(it),
                    water,
                    true,
                    builder,
                    context,
                    s,
                    g,
                ) {
                    return false;
                }
            }
        }
        // Add the remaining industries according to their probabilities
        for _ in 0..total_amount {
            let mut r = s.shared().random_range(p.total as u32);
            let mut it = IndustryType::from_base(0);
            while r >= p.probs[usize::from(it.base())] {
                r = r.wrapping_sub(p.probs[usize::from(it.base())]);
                it = IndustryType::from_base(it.base() + 1);
                native_assert!(s.assertions() => it.base() < IndustryType::NUM_INDUSTRYTYPES.base());
            }
            native_assert!(s.assertions() => p.probs[usize::from(it.base())] > 0);
            if !place_initial_industry(it, water, false, builder, context, s, g) {
                return false;
            }
        }
    }
    super::industry_build_data_reset(builder);
    true
}
/// Original `CheckIndustries`: verify whether the generated industries are complete, and
/// warn the user if not. The builder, tables and returned immutable specs remain live for
/// this invocation.
pub(crate) fn check_industries(
    builder: *const super::Builder,
    s: &Services,
    g: &GenerationServices,
) {
    let mut count = 0;
    for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
        if super::get_industry_type_count(builder, IndustryType::from_base(it), s) > 0 {
            continue; // Types of existing industries can be skipped.
        }
        let mut force_at_least_one = false;
        let chance = get_scaled_industry_generation_probability(
            IndustryType::from_base(it),
            None,
            &mut force_at_least_one,
            s,
            g,
        );
        if chance == 0 || !force_at_least_one {
            continue; // Types that are not available can be skipped.
        }
        let is = industrytype::get_industry_spec(IndustryType::from_base(it));
        show_error_message(
            &get_encoded_string(
                STR_ERROR_NO_SUITABLE_PLACES_FOR_INDUSTRIES,
                // SAFETY: `GetIndustrySpec` returns a live spec of the process-lifetime table.
                &[StringParameterData::Integer(u64::from(unsafe {
                    (*is).name
                }))],
            ),
            &get_encoded_string(STR_ERROR_NO_SUITABLE_PLACES_FOR_INDUSTRIES_EXPLANATION, &[]),
            WarningLevel::WL_WARNING,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
        count += 1;
        if count >= 3 {
            break; // Don't swamp the user with errors.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargo_type::CargoType;
    use crate::industry::{
        Allocation, ConstructionServices, Industry, IndustryCommandServices, ShellHandle,
        TownHandle, TransactionServices, openttd_rust_industry_builder_destroy,
        openttd_rust_industry_builder_new, resolver,
    };
    use crate::industrytype::{IndustrySpec, NativeVec};
    use crate::newgrf_callbacks::{CallbackID, IndustryCallbackMask, IndustryCallbackMasks};
    use crate::newgrf_commons::StandardSpriteGroup;
    use crate::newgrf_spritegroup::{
        self, ResolverObject, ResolverResult, ResultValue, SpriteGroup,
    };
    use crate::tile_type::{TileIndex, TileType};
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::ptr;

    const TEST_TYPE: IndustryType = IndustryType::from_base(204);
    static ROOT: SpriteGroup = newgrf_spritegroup::NATIVE_GROUP;

    thread_local! {
        static TEMP_OWNER: Cell<*mut Industry> = const { Cell::new(ptr::null_mut()) };
        static LIVE_OWNER: Cell<*mut Industry> = const { Cell::new(ptr::null_mut()) };
        static CATCHMENT: Cell<*const crate::station::CatchmentServices> = const { Cell::new(ptr::null()) };
        static OBSERVED_CREATION_TYPES: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        static RESTORED_COMPANIES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static ALLOCATED: Cell<u16> = const { Cell::new(0) };
    }

    struct SpecGuard {
        saved: Option<IndustrySpec>,
    }

    impl Drop for SpecGuard {
        fn drop(&mut self) {
            if let Some(saved) = self.saved.take() {
                // SAFETY: Restores the process-lifetime spec entry exclusively owned by this test.
                unsafe {
                    *industrytype::get_industry_spec(TEST_TYPE) = saved;
                }
            }
        }
    }

    extern "C" fn zero_random(_: *mut c_void) -> u32 {
        0
    }
    extern "C" fn town_index(_: u32) -> u16 {
        0
    }
    extern "C" fn town_by_id(_: u32) -> *mut crate::town_type::TownHandle {
        ptr::dangling_mut()
    }
    extern "C" fn catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT.get()
    }
    extern "C" fn industry_id(_: *mut ShellHandle) -> IndustryID {
        IndustryID::Invalid
    }
    extern "C" fn industry_owner(_: *mut ShellHandle) -> *mut Industry {
        TEMP_OWNER.get()
    }
    extern "C" fn industry_neutral(_: *mut ShellHandle) -> *mut crate::station_type::BaseStation {
        ptr::null_mut()
    }
    unsafe extern "C" fn command_owner(_: *mut ShellHandle) -> *mut Industry {
        TEMP_OWNER.get()
    }
    unsafe extern "C" fn set_town(_: *mut ShellHandle, _: *const TownHandle) {}
    unsafe extern "C" fn set_psa(
        _: *mut ShellHandle,
        _: *mut crate::newgrf_storage::BasePersistentStorageArray,
    ) {
    }
    unsafe extern "C" fn resolver_town(_: *mut ShellHandle) -> *const crate::town_type::TownHandle {
        ptr::dangling()
    }
    unsafe extern "C" fn temporary_shell(
        owner: *mut Industry,
        context: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *mut ShellHandle),
    ) {
        let previous = TEMP_OWNER.replace(owner);
        // SAFETY: `owner` lives on the caller's stack for the synchronous visit.
        unsafe { visit(context, owner.cast()) };
        TEMP_OWNER.set(previous);
    }
    unsafe extern "C" fn can_allocate() -> bool {
        true
    }
    unsafe extern "C" fn allocate(_: u32) -> Allocation {
        let id = ALLOCATED.get() + 1;
        ALLOCATED.set(id);
        Allocation {
            shell: ptr::dangling_mut(),
            owner: LIVE_OWNER.get(),
            id,
        }
    }
    unsafe extern "C" fn company_none() -> u8 {
        9
    }
    unsafe extern "C" fn restore_company(previous: u8) {
        RESTORED_COMPANIES.with_borrow_mut(|r| r.push(previous));
    }
    unsafe extern "C" fn increase_progress(_: *mut GenerationContext, _: bool) -> bool {
        true
    }
    unsafe extern "C" fn directory_dirty(_: u8) {}
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn commands() -> &'static crate::services::CommandServices {
        const COMMANDS: crate::services::CommandServices = crate::services::CommandServices {
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            ..crate::test_tables::COMMANDS
        };
        &COMMANDS
    }
    extern "C" fn command_post() -> &'static crate::command_post::Services {
        const POST: crate::command_post::Services = crate::command_post::Services {
            command: commands,
            network: crate::test_tables::unreachable0,
            session: crate::test_tables::unreachable0,
        };
        &POST
    }
    unsafe extern "C" fn observe_location_callback(
        root: *const SpriteGroup,
        ro: *mut ResolverObject,
    ) -> ResultValue {
        assert_eq!(root, (&raw const ROOT).cast());
        // SAFETY: Live resolver object passed synchronously by `resolve_callback`.
        let (callback, param2) = unsafe { ((*ro).callback, (*ro).callback_param2) };
        assert_eq!(callback, CallbackID::CBID_INDUSTRY_LOCATION);
        OBSERVED_CREATION_TYPES.with_borrow_mut(|v| v.push(param2));
        ResolverResult::Monostate.into()
    }
    const SPRITE_GROUPS: newgrf_spritegroup::Services =
        newgrf_spritegroup::native_table(observe_location_callback);
    extern "C" fn sprite_groups() -> *const newgrf_spritegroup::Services {
        &SPRITE_GROUPS
    }

    fn install_location_test_spec() -> SpecGuard {
        let layouts = NativeVec::from_vec(vec![NativeVec::new()]);
        let default_group = usize::try_from(StandardSpriteGroup::Default.to_underlying()).unwrap();
        let purchase_group =
            usize::try_from(StandardSpriteGroup::Purchase.to_underlying()).unwrap();
        let spec_ptr = industrytype::get_industry_spec(TEST_TYPE);
        // SAFETY: `TEST_TYPE` (204) is reserved for this test and restored by `SpecGuard`.
        let mut test_spec = unsafe { (*spec_ptr).clone() };
        test_spec.enabled = true;
        test_spec.layouts = layouts;
        test_spec.check_proc = CheckProc::CHECK_NOTHING.to_underlying();
        test_spec.behaviour = 0;
        test_spec.callback_mask =
            IndustryCallbackMasks::from_element(IndustryCallbackMask::Location).base();
        test_spec.conflicting = [IndustryType::IT_INVALID.base(); 3];
        test_spec.produced_cargo = [CargoType::INVALID_CARGO.base(); 16];
        test_spec.accepts_cargo = [CargoType::INVALID_CARGO.base(); 16];
        test_spec.grf_prop.spritegroups[default_group] = (&raw const ROOT).cast();
        test_spec.grf_prop.spritegroups[purchase_group] = (&raw const ROOT).cast();
        // SAFETY: `spec_ptr` is the live spec table entry for `TEST_TYPE`; `SpecGuard` restores it.
        let saved = unsafe { std::mem::replace(&mut *spec_ptr, test_spec) };
        SpecGuard { saved: Some(saved) }
    }

    fn make_placement_services(
        shared: &'static crate::services::Services,
    ) -> (Services, GenerationServices) {
        let environment = crate::test_kit::leak(crate::services::EnvironmentServices {
            editor: no,
            freeform_edges: yes,
        });
        let resolver = crate::test_kit::leak(resolver::ResolverServices {
            shared,
            set_psa,
            town: resolver_town,
            ..crate::test_tables::INDUSTRY_RESOLVER
        });
        let construction = crate::test_kit::leak(ConstructionServices {
            set_town,
            clear_tile: crate::test_tables::unreachable2,
            make_industry: crate::test_tables::unreachable5,
            set_construction_counter: crate::test_tables::unreachable2,
            set_construction_stage: crate::test_tables::unreachable2,
            translated_gfx: crate::test_tables::unreachable1,
        });
        let commands = crate::test_kit::leak(IndustryCommandServices {
            shared,
            get: crate::test_tables::unreachable1,
            owner: command_owner,
            valid_company: crate::test_tables::unreachable1,
        });
        let transaction = crate::test_kit::leak(TransactionServices {
            population: crate::test_tables::unreachable1,
            town_position: crate::test_tables::unreachable1,
            industry: crate::test_tables::unreachable1,
            edge_distance: crate::test_tables::unreachable2,
            set_company: crate::test_tables::unreachable1,
            temporary_shell,
            ignore_restrictions: crate::test_tables::unreachable0,
            can_allocate,
            allocate,
            local_company: crate::test_tables::unreachable0,
        });
        let services = Services {
            commands,
            company_none,
            construction,
            directory_dirty,
            environment,
            resolver,
            restore_company,
            shared,
            transaction,
            ..Services::TEST_TABLE
        };
        let generation = GenerationServices {
            environment: *environment,
            scale_by_land_proportion: crate::test_tables::unreachable1,
            set_progress: crate::test_tables::unreachable3,
            increase_progress,
        };
        (services, generation)
    }

    /// `PlaceInitialIndustry` forwards `IACT_MAPGENERATION` through `place_industry` and
    /// `create_new_industry_with_services` into `CBID_INDUSTRY_LOCATION`'s `callback_param2`
    /// for both forced (`try_hard`) and weighted initial placements.
    #[test]
    fn place_initial_industry_passes_map_generation_creation_type() {
        const SETTINGS: crate::settings_type::SettingAddresses =
            crate::settings_type::SettingAddresses {
                economy_type: &0,
                industry_platform: &0,
                land_generator: &0,
                landscape: &0,
                multiple_industry_per_town: &true,
                station_serve_neutral: &false,
                ..crate::settings_type::SettingAddresses::NULL
            };
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        map.set_tile_type(TileIndex::from_base(0), TileType::MP_HOUSE);
        let shared = crate::test_kit::leak(crate::services::Services {
            command_post,
            settings: &SETTINGS,
            station_catchment: catchment,
            sprite_groups,
            town_index,
            town_by_id,
            ..crate::services::fixture(ptr::null_mut(), zero_random)
        });
        CATCHMENT.set(crate::test_kit::leak(crate::station::CatchmentServices {
            shared,
            industry_id,
            industry_owner,
            industry_neutral,
            station_count: crate::test_tables::const_default0,
            ..crate::test_tables::CATCHMENT
        }));
        let (services, generation) = make_placement_services(shared);
        let _spec_guard = install_location_test_spec();

        OBSERVED_CREATION_TYPES.with_borrow_mut(Vec::clear);
        RESTORED_COMPANIES.with_borrow_mut(Vec::clear);
        ALLOCATED.set(0);

        for try_hard in [true, false] {
            let mut allocated = Industry::default();
            LIVE_OWNER.set(&raw mut allocated);
            let builder = openttd_rust_industry_builder_new();
            assert!(place_initial_industry(
                TEST_TYPE,
                false,
                try_hard,
                builder,
                ptr::null_mut(),
                &services,
                &generation,
            ));
            // SAFETY: `builder` was created by `openttd_rust_industry_builder_new`.
            unsafe { openttd_rust_industry_builder_destroy(builder) };
            LIVE_OWNER.set(ptr::null_mut());
        }

        let expected = u32::from(IndustryAvailabilityCallType::IACT_MAPGENERATION.to_underlying());
        OBSERVED_CREATION_TYPES.with_borrow(|v| assert_eq!(v.as_slice(), &[expected, expected]));
        RESTORED_COMPANIES.with_borrow(|v| assert_eq!(v.as_slice(), &[9, 9]));
        assert_eq!(ALLOCATED.get(), 2);
    }
}
