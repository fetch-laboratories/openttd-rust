/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry destruction and tile and parent trigger traversal. Station deletion, cargo
//! invalidation and resolver calls can revisit Rust; map storage stays native.
use super::resolver::IndustryAnimationBase;
use super::{Industry, Services, TileArea};
use crate::clear_map::{ClearGround, ClearTile};
use crate::company_type::Owner;
use crate::industry_type::IndustryID;
use crate::industry_type::{
    IndustryAnimationTrigger, IndustryAnimationTriggers, IndustryRandomTrigger,
    IndustryRandomTriggers,
};
use crate::industrytype::{IndustryBehaviour, IndustryBehaviours};
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_debug::delete_newgrf_inspect_window;
use crate::newgrf_spritegroup::{ResolverObjectMethods, VarSpriteGroupScope};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::window_func::close_window_by_id;
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr;

#[repr(C)]
pub struct LifecycleServices {
    pub restoration: *const crate::water::RestorationServices,
    pub subsidies: extern "C" fn() -> *const crate::subsidy::Services,
    pub random_triggers: unsafe extern "C" fn(u32) -> u8,
    pub set_random_triggers: unsafe extern "C" fn(u32, u8),
    pub random_bits: unsafe extern "C" fn(u32) -> u8,
    pub set_random_bits: unsafe extern "C" fn(u32, u8),
}

/// `for (TileIndex tile : area)`, through the shared orthogonal tile iterator. The map
/// width is a power of two.
pub(super) fn tiles(area: TileArea, size_x: u32, mut operation: impl FnMut(TileIndex)) {
    for tile in area.tiles(crate::map_func::Map::from_log_x(size_x.ilog2())) {
        operation(tile);
    }
}

/// Original `Industry::~Industry`.
///
/// # Safety
/// `owner` is a live industry of the pool, whose slot is still published. Tables/map are valid for
/// the call. No callback destroys this industry.
pub(super) unsafe fn industry_destruct(i: *mut Industry, s: &Services, w: &LifecycleServices) {
    // `CleaningPool()`: cleaning drops the records alone and does not come here.
    let area = super::location(i);
    // Industry can also be destroyed when not fully initialized.
    // This means that we do not have to clear tiles either.
    // Also we must not decrement industry counts in that case.
    if area.w == 0 {
        return;
    }
    let id = super::industry_index(i);
    let shared = s.shared();
    let size_x = shared.map().size_x();
    let has_neutral_station = !super::neutral_station(i).is_null();
    // Every read is of the map as it stands: the tiles below change under this view.
    let world = crate::map_func::World::new(shared);
    // SAFETY: The caller's live tables; no reference to the industry or to a tile spans a call.
    tiles(area, size_x, |tile_cur| unsafe {
        if world.is_tile_type(tile_cur, TileType::MP_INDUSTRY) {
            if world.get_industry_index(tile_cur) == id {
                delete_newgrf_inspect_window(GrfSpecFeature::GSF_INDUSTRYTILES, tile_cur.base());
                // MakeWaterKeepingClass() can also handle 'land'
                crate::water::make_water_keeping_class(
                    shared,
                    &*(shared.water_services)(),
                    &*w.restoration,
                    tile_cur,
                    Owner::OWNER_NONE,
                );
            }
        } else if world.is_tile_type(tile_cur, TileType::MP_STATION) && world.is_oil_rig(tile_cur) {
            crate::station_cmd::delete_oil_rig((shared.station_commands)(), tile_cur);
        }
    });
    if has_neutral_station {
        // Remove possible docking tiles
        // SAFETY: The live station command table; the industry is not borrowed.
        tiles(super::location(i), size_x, |tile_cur| unsafe {
            crate::station_cmd::clear_docking_tiles_checking_neighbours(
                (shared.station_commands)(),
                tile_cur,
            );
        });
    }
    let r#type = super::industry_type(i);
    if IndustryBehaviours::from_base(unsafe {
        (*crate::industrytype::get_industry_spec(r#type)).behaviour
    })
    .test(IndustryBehaviour::PlantFields)
    {
        let mut ta = TileArea {
            tile: super::location(i).tile,
            w: 0,
            h: 0,
        };
        ta.expand(21, world.dimensions, world.size_y());
        // Remove the farmland and convert it to regular tiles over time.
        tiles(ta, size_x, |tile_cur| {
            if !world.is_tile_type(tile_cur, TileType::MP_CLEAR) {
                return;
            }
            let clear = ClearTile::new(&world, tile_cur);
            if clear.is_clear_ground(ClearGround::CLEAR_FIELDS)
                && clear.field().get_industry_index_of_field() == id
            {
                world.set_industry_index_of_field(tile_cur, IndustryID::Invalid);
            }
        });
    }
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    unsafe {
        // don't let any disaster vehicle target invalid industry
        crate::disaster::release_disasters_targeting_industry(s.shared(), id);
        // Clear the persistent storage.
        let psa = (*i).psa;
        if !psa.is_null() {
            (s.shared().sprite_groups().storage().delete_storage)(psa);
        }
        super::industry_registry_erase(
            (s.shared().sprite_groups().industry_builder)(),
            super::industry_type(i),
            id,
        );
        crate::news_func::delete_industry_news(id);
        close_window_by_id(
            WindowClass::WC_INDUSTRY_VIEW,
            WindowNumber::from(id),
            true,
            0,
        );
        close_window_by_id(
            WindowClass::WC_INDUSTRY_PRODUCTION,
            WindowNumber::from(id),
            true,
            0,
        );
        delete_newgrf_inspect_window(GrfSpecFeature::GSF_INDUSTRIES, u32::from(id.base()));
        (&*(w.subsidies)()).delete_with(crate::source_type::Source::industry(id));
        crate::cargo_storage::CargoPacket::invalidate_all_from_source(
            crate::source_type::Source::industry(id),
        );
    }
    let c = crate::station::Ctx::from_shared(s.shared());
    // SAFETY: Live industry; the visits mutate only station delivery lists.
    unsafe {
        crate::station::for_each_station(super::stations_near(i), |near| {
            crate::station::remove_industry_to_deliver((c.c.owner)(near.station), i);
        });
    }
}

/// Original `DoTriggerIndustryTileRandomisation`: trigger random triggers for an industry
/// tile and reseed its random bits. Returns the bits to reseed for the industry, which the
/// caller collects.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DoTriggerIndustryTileRandomisation keeps the original's implicit C++ integer conversions"
)]
unsafe fn do_trigger_industry_tile_randomisation(
    tile: TileIndex,
    trigger: IndustryRandomTrigger,
    ind: *mut Industry,
    s: &Services,
    w: &LifecycleServices,
) -> u32 {
    let map = crate::map_func::World::new(s.shared());
    native_assert!(map.is_valid_tile(tile) && map.is_tile_type(tile, TileType::MP_INDUSTRY));

    let gfx = crate::industry_map::get_industry_gfx(s.shared(), tile);
    let itspec = crate::industrytype::get_industry_tile_spec(gfx);

    // SAFETY: The tile spec array is live; an immediate read.
    if !unsafe { (*itspec).grf_prop.has_sprite_groups() } {
        return 0;
    }
    let mut object = super::resolver::IndustryTileResolverObject::new(
        s.resolver(),
        &super::resolver::IndustryTileResolverArgs {
            callback: CallbackID::CBID_RANDOM_TRIGGER,
            ..super::resolver::IndustryTileResolverArgs::new(gfx, tile, ind)
        },
    );
    let waiting_random_triggers =
        IndustryRandomTriggers::from_base(unsafe { (w.random_triggers)(tile.base()) })
            .with(IndustryRandomTriggers::from_element(trigger));
    unsafe { (w.set_random_triggers)(tile.base(), waiting_random_triggers.base()) }; // store now for var 5F
    object.set_waiting_random_triggers(waiting_random_triggers);

    object.resolve_rerandomisation();

    // Store remaining triggers.
    let waiting_random_triggers = waiting_random_triggers & !object.get_used_random_triggers();
    unsafe { (w.set_random_triggers)(tile.base(), waiting_random_triggers.base()) };

    // Rerandomise tile bits
    let new_random_bits = s.shared().random() as u8;
    let mut random_bits = unsafe { (w.random_bits)(tile.base()) };
    let own = object.reseed(VarSpriteGroupScope::VSG_SCOPE_SELF);
    random_bits &= !(own as u8);
    random_bits |= new_random_bits & own as u8;
    unsafe {
        (w.set_random_bits)(tile.base(), random_bits);
        (s.shared().mark_dirty)(tile.base());
    }

    object.reseed(VarSpriteGroupScope::VSG_SCOPE_PARENT)
}
/// Original `DoReseedIndustry`: reseeds the random bits of an industry.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DoReseedIndustry keeps the original's implicit C++ integer conversions"
)]
unsafe fn do_reseed_industry(ind: *mut Industry, reseed: u32, s: &Services) {
    if reseed == 0 || ind.is_null() {
        return;
    }
    let random_bits = s.shared().random() as u16;
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        let field = ptr::addr_of_mut!((*ind).random);
        ptr::write(field, ptr::read(field) & reseed as u16);
        ptr::write(field, ptr::read(field) | (random_bits & reseed as u16));
    }
}
/// Original `TriggerIndustryTileRandomisation`: trigger a random trigger for a single
/// industry tile.
///
/// # Safety
/// Live industry of this industry tile and immutable tables; serial call.
pub(crate) unsafe fn trigger_industry_tile_randomisation(
    tile: TileIndex,
    trigger: IndustryRandomTrigger,
    i: *mut Industry,
    s: &Services,
    w: &LifecycleServices,
) {
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    let reseed_industry = unsafe { do_trigger_industry_tile_randomisation(tile, trigger, i, s, w) };
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    unsafe { do_reseed_industry(i, reseed_industry, s) };
}
/// `TriggerIndustryTileRandomisation`.
///
/// # Safety
/// As `trigger_industry_tile_randomisation`; the tables are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_randomise_tile(
    tile: u32,
    trigger: u8,
    i: *mut Industry,
    services: *const Services,
    lifecycle: *const LifecycleServices,
) {
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    unsafe {
        trigger_industry_tile_randomisation(
            TileIndex::from_base(tile),
            IndustryRandomTrigger::from_underlying(trigger),
            i,
            &*services,
            &*lifecycle,
        );
    }
}
/// Original `TriggerIndustryRandomisation`: trigger a random trigger for all industry tiles.
///
/// # Safety
/// Live industry and map with valid original trigger; tables outlive this call.
pub(crate) unsafe fn trigger_industry_randomisation(
    i: *mut Industry,
    trigger: IndustryRandomTrigger,
    size_x: u32,
    s: &Services,
    w: &LifecycleServices,
) {
    let id = super::industry_index(i);
    let mut reseed_industry = 0;
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    tiles(super::location(i), size_x, |tile| unsafe {
        if super::tile_belongs_to_industry(&crate::map_func::World::new(s.shared()), tile, id) {
            reseed_industry |= do_trigger_industry_tile_randomisation(tile, trigger, i, s, w);
        }
    });
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    unsafe { do_reseed_industry(i, reseed_industry, s) };
}
/// `TriggerIndustryRandomisation`.
///
/// # Safety
/// As `trigger_industry_randomisation`; the tables are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_randomise(
    i: *mut Industry,
    trigger: u8,
    size_x: u32,
    services: *const Services,
    lifecycle: *const LifecycleServices,
) {
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    unsafe {
        trigger_industry_randomisation(
            i,
            IndustryRandomTrigger::from_underlying(trigger),
            size_x,
            &*services,
            &*lifecycle,
        );
    }
}
/// Original `DoTriggerIndustryTileAnimation`.
unsafe fn do_trigger_industry_tile_animation(
    tile: TileIndex,
    iat: IndustryAnimationTrigger,
    random: u32,
    var18_extra: u32,
    s: &Services,
) -> bool {
    let itspec = crate::industrytype::get_industry_tile_spec(
        crate::industry_map::get_industry_gfx(s.shared(), tile),
    );
    // SAFETY: The tile spec array is live; one field-sized read.
    if !IndustryAnimationTriggers::from_base(unsafe { (*itspec).animation.triggers }).test(iat) {
        return false;
    }
    IndustryAnimationBase::change_animation_frame(
        CallbackID::CBID_INDTILE_ANIMATION_TRIGGER,
        itspec.cast_const().cast(),
        super::get_by_tile(&crate::map_func::World::new(s.shared()).types, tile),
        tile,
        random,
        u32::from(iat.to_underlying()) | var18_extra,
        0,
    );
    true
}
/// Original `TriggerIndustryTileAnimation` and
/// `TriggerIndustryTileAnimation_ConstructionStageChanged`, whose caller passes `extra`.
///
/// # Safety
/// Industry tile and valid original trigger; native frame service may reenter.
pub(crate) unsafe fn trigger_industry_tile_animation(
    tile: TileIndex,
    iat: IndustryAnimationTrigger,
    extra: u32,
    s: &Services,
) -> bool {
    let random = s.shared().random();
    unsafe { do_trigger_industry_tile_animation(tile, iat, random, extra, s) }
}
/// `TriggerIndustryTileAnimation`.
///
/// # Safety
/// As `trigger_industry_tile_animation`; the tables are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_animate_tile_abi(
    tile: u32,
    trigger: u8,
    extra: u32,
    services: *const Services,
) -> u8 {
    u8::from(unsafe {
        trigger_industry_tile_animation(
            TileIndex::from_base(tile),
            IndustryAnimationTrigger::from_underlying(trigger),
            extra,
            &*services,
        )
    })
}
/// Original `TriggerIndustryAnimation`.
///
/// # Safety
/// Live industry and map; immutable tables and valid original trigger.
pub(crate) unsafe fn trigger_industry_animation(
    i: *mut Industry,
    iat: IndustryAnimationTrigger,
    size_x: u32,
    s: &Services,
) -> bool {
    let id = super::industry_index(i);
    let mut ret = true;
    let mut random = s.shared().random();
    // SAFETY: The caller's contract: live tables and a live industry, to which no reference is
    // held.
    tiles(super::location(i), size_x, |tile| unsafe {
        if super::tile_belongs_to_industry(&crate::map_func::World::new(s.shared()), tile, id) {
            if do_trigger_industry_tile_animation(tile, iat, random, 0, s) {
                // SB does not mask its input, so the draw can set high bits too.
                crate::bitmath_func::sb(&mut random, 0, 16, s.shared().random());
            } else {
                ret = false;
            }
        }
    });
    ret
}
/// `TriggerIndustryAnimation`.
///
/// # Safety
/// As `trigger_industry_animation`; the tables are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_animate_abi(
    i: *mut Industry,
    trigger: u8,
    size_x: u32,
    services: *const Services,
) -> u8 {
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    u8::from(unsafe {
        trigger_industry_animation(
            i,
            IndustryAnimationTrigger::from_underlying(trigger),
            size_x,
            &*services,
        )
    })
}
