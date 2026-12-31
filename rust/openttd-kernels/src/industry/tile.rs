/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry tile construction, builtin animation, tile-loop control, cargo, description and click.
//! Map writes and
//! resolver callbacks can reenter.
// Retain the original tick masks for source comparison.
#![allow(clippy::verbose_bit_mask)]
use super::resolver::IndustryAnimationBase;
use super::{IndustryCost, Services, SpecHandle};
use crate::animated_tile::add_animated_tile;
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_type::{CargoArray, CargoType, CargoTypes, is_valid_cargo_type};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::company_type::{CompanyID, Owner};
use crate::economy_type::{ExpensesType, Price};
use crate::effectvehicle_func::EffectVehicleType;
use crate::industry_type::{
    INDUSTRY_COMPLETED, INDUSTRY_NUM_INPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    IndustryAnimationTrigger, IndustryGfx, IndustryRandomTrigger,
};
use crate::industrytype::{
    IndustryBehaviour, IndustryBehaviours, IndustryTileSpec, IndustryTileSpecialFlag,
    IndustryTileSpecialFlags, get_industry_spec, get_industry_tile_spec,
};
use crate::map_func::World;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::CALLBACK_FAILED;
use crate::newgrf_callbacks::{CallbackID, IndustryTileCallbackMask, IndustryTileCallbackMasks};
use crate::openttd::GameMode;
use crate::random_func;
use crate::raw_field::read_field;
use crate::services::CommandCostServices;
use crate::settings_type::settings_client;
use crate::slope_func::{get_slope_max_z, is_steep_slope};
use crate::slope_type::Slope;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::strings_type::StringID;
use crate::table::industry_land::INDUSTRY_ANIM_OFFS_TOFFEE;
use crate::table::strings::STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION;
use crate::tile_cmd::TileDesc;
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::timer_game_tick::tick_counter;
use crate::viewport::mark_tile_dirty_by_tile;
use crate::window::installed::show_industry_view_window;

#[repr(C)]
pub struct TileAcceptance {
    pub cargo: [u8; INDUSTRY_NUM_INPUTS],
    pub amount: [i8; INDUSTRY_NUM_INPUTS],
    pub accepts_all: bool,
    pub accepts_callback: bool,
    pub amount_callback: bool,
}
crate::abi::service_table! {
    fn abi_service_table;
    /// The industry tile tables.
    "OpenTTDIndustryTileServices" ["industry_tile"] => pub struct TileServices {
        /// The industry resolver table, which points at this table.
        pub resolver: unsafe extern "C" fn() -> *const super::resolver::ResolverServices,
        /// The shared table.
        pub shared: *const crate::services::Services,
    }
}
impl TileServices {
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: The tables live for the process.
        unsafe { &*self.shared }
    }
    /// The industry resolver table.
    #[expect(unsafe_code, reason = "a reference to a process-lifetime table")]
    fn resolver(&self) -> &super::resolver::ResolverServices {
        // SAFETY: The tables live for the process.
        unsafe { &*(self.resolver)() }
    }
    /// `GetIndustryTileCallback(callback, 0, 0, gfx, Industry::GetByTile(tile), tile)`.
    fn tile_callback(
        &self,
        world: &World<'_>,
        tile: TileIndex,
        gfx: IndustryGfx,
        callback: CallbackID,
    ) -> u16 {
        let industry = super::get_by_tile(&world.types, tile);
        super::resolver::get_industry_tile_callback(
            self.resolver(),
            &super::resolver::IndustryTileResolverArgs {
                callback,
                ..super::resolver::IndustryTileResolverArgs::new(gfx, tile, industry)
            },
            crate::newgrf_spritegroup::RegisterSpan::EMPTY,
        )
    }
}
fn ambient() -> bool {
    settings_client().sound.ambient.get()
}
/// `if (_settings_client.sound.ambient) SndPlayTileFx(sound, tile)`.
pub(super) fn ambient_sound(tile: TileIndex, sound: SoundFx, s: &Services) {
    if ambient() {
        snd_play_tile_fx(s.shared(), sound.into(), tile);
    }
}
fn delete_animated_tile(tile: TileIndex) {
    crate::animated_tile::delete_animated_tile(tile, false);
}
/// `AnimateSugarSieve`.
fn animate_sugar_sieve(tile: TileIndex, s: &Services, world: &World<'_>) {
    let mut m = world.get_animation_frame(tile).wrapping_add(1);
    if ambient() {
        match m & 7 {
            2 => snd_play_tile_fx(s.shared(), SoundFx::SND_2D_SUGAR_MINE_1.into(), tile),
            6 => snd_play_tile_fx(s.shared(), SoundFx::SND_29_SUGAR_MINE_2.into(), tile),
            _ => {}
        }
    }
    if m >= 96 {
        m = 0;
        delete_animated_tile(tile);
    }
    world.set_animation_frame(tile, m);
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimateToffeeQuarry`.
fn animate_toffee_quarry(tile: TileIndex, s: &Services, world: &World<'_>) {
    let mut m = world.get_animation_frame(tile);
    // The original reads past its table for a frame outside it, which a map can hold after its
    // NewGRF tile is gone; no sound plays for one here, and the test below resets it.
    if INDUSTRY_ANIM_OFFS_TOFFEE.get(usize::from(m)) == Some(&0xff) {
        ambient_sound(tile, SoundFx::SND_30_TOFFEE_QUARRY, s);
    }
    m = m.wrapping_add(1);
    if m >= 70 {
        m = 0;
        delete_animated_tile(tile);
    }
    world.set_animation_frame(tile, m);
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimateBubbleCatcher`.
fn animate_bubble_catcher(tile: TileIndex, s: &Services, world: &World<'_>) {
    let mut m = world.get_animation_frame(tile).wrapping_add(1);
    if m >= 40 {
        m = 0;
        delete_animated_tile(tile);
    }
    world.set_animation_frame(tile, m);
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimatePowerPlantSparks`.
fn animate_power_plant_sparks(tile: TileIndex, s: &Services, world: &World<'_>) {
    let m = world.get_animation_frame(tile);
    if m == 6 {
        world.set_animation_frame(tile, 0);
        delete_animated_tile(tile);
    } else {
        world.set_animation_frame(tile, m.wrapping_add(1));
    }
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimateToyFactory`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "AnimateToyFactory keeps the original's implicit C++ integer conversions"
)]
fn animate_toy_factory(tile: TileIndex, s: &Services, world: &World<'_>) {
    let mut m = world.get_animation_frame(tile).wrapping_add(1);
    match m {
        1 => ambient_sound(tile, SoundFx::SND_2C_TOY_FACTORY_1, s),
        23 => ambient_sound(tile, SoundFx::SND_2B_TOY_FACTORY_2, s),
        28 => ambient_sound(tile, SoundFx::SND_2A_TOY_FACTORY_3, s),
        _ => {
            if m >= 50 {
                let mut n = u32::from(world.get_industry_animation_loop(tile)).wrapping_add(1);
                m = 0;
                if n >= 8 {
                    n = 0;
                    delete_animated_tile(tile);
                }
                world.set_industry_animation_loop(tile, n as u8);
            }
        }
    }
    world.set_animation_frame(tile, m);
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimatePlasticFountain`.
fn animate_plastic_fountain(tile: TileIndex, gfx: IndustryGfx, s: &Services, world: &World<'_>) {
    let gfx = if gfx < IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_8 {
        IndustryGfx::from_base(gfx.base().wrapping_add(1))
    } else {
        IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_1
    };
    world.set_industry_gfx(tile, gfx);
    mark_tile_dirty_by_tile(s.shared(), tile);
}
/// `AnimateOilWell`.
fn animate_oil_well(tile: TileIndex, mut gfx: IndustryGfx, svc: &Services, world: &World<'_>) {
    let b = random_func::chance16(1, 7);
    let mut m = world.get_animation_frame(tile).wrapping_add(1);
    // `m == 4 && (m = 0, ++gfx) == GFX_OILWELL_ANIMATED_3 + 1 && (gfx = GFX_OILWELL_ANIMATED_1, b)`
    let last = m == 4
        && {
            m = 0;
            gfx = IndustryGfx::from_base(gfx.base().wrapping_add(1));
            gfx.base() == IndustryGfx::GFX_OILWELL_ANIMATED_3.base() + 1
        }
        && {
            gfx = IndustryGfx::GFX_OILWELL_ANIMATED_1;
            b
        };
    if last {
        world.set_industry_gfx(tile, IndustryGfx::GFX_OILWELL_NOT_ANIMATED);
        world.set_industry_construction_stage(tile, 3);
        delete_animated_tile(tile);
    } else {
        world.set_animation_frame(tile, m);
        world.set_industry_gfx(tile, gfx);
    }
    mark_tile_dirty_by_tile(svc.shared(), tile);
}
/// `AnimateMineTower`.
fn animate_mine_tower(tile: TileIndex, s: &Services, world: &World<'_>) {
    let state = (tick_counter() & 0x7ff) as i32 - 0x400;
    if state < 0 {
        return;
    }
    if state < 0x1a0 {
        if !(0x20..0x180).contains(&state) {
            let m = world.get_animation_frame(tile);
            if m & 0x40 == 0 {
                world.set_animation_frame(tile, m | 0x40);
                ambient_sound(tile, SoundFx::SND_0B_MINE, s);
            }
            if state & 7 != 0 {
                return;
            }
        } else if state & 3 != 0 {
            return;
        }
        let mut m = world.get_animation_frame(tile).wrapping_add(1) | 0x40;
        if m > 0xc2 {
            m = 0xc0;
        }
        world.set_animation_frame(tile, m);
        mark_tile_dirty_by_tile(s.shared(), tile);
    } else if (0x200..0x3a0).contains(&state) {
        let i = if (0x220..0x380).contains(&state) {
            3
        } else {
            7
        };
        if state & i != 0 {
            return;
        }
        let mut m = (world.get_animation_frame(tile) & 0xbf).wrapping_sub(1);
        if m < 0x80 {
            m = 0x82;
        }
        world.set_animation_frame(tile, m);
        mark_tile_dirty_by_tile(s.shared(), tile);
    }
}
/// `AnimateNewIndustryTile` (`newgrf_industrytiles.cpp`).
fn animate_new_industry_tile(tile: TileIndex, world: &World<'_>) {
    let itspec = get_industry_tile_spec(world.get_industry_gfx(tile));
    if itspec.is_null() {
        return;
    }

    IndustryAnimationBase::animate_tile(
        itspec,
        super::get_by_tile(&world.types, tile),
        tile,
        // SAFETY: A non-null tile spec is a live record of the process-lifetime table.
        IndustryTileSpecialFlags::from_base(unsafe { (*itspec).special_flags })
            .test(IndustryTileSpecialFlag::NextFrameRandomBits),
        0,
    );
}
/// `AnimateTile_Industry`.
pub(crate) fn animate_tile_industry(tile: TileIndex, s: &Services) {
    let world = World::new(s.shared());
    let gfx = world.get_industry_gfx(tile);
    // SAFETY: A tile spec is a live record of the process-lifetime table.
    if AnimationStatus::from_underlying(unsafe { (*get_industry_tile_spec(gfx)).animation.status })
        != AnimationStatus::NoAnimation
    {
        animate_new_industry_tile(tile, &world);
        return;
    }
    match gfx {
        IndustryGfx::GFX_SUGAR_MINE_SIEVE if tick_counter() & 1 == 0 => {
            animate_sugar_sieve(tile, s, &world);
        }
        IndustryGfx::GFX_TOFFEE_QUARRY if tick_counter() & 3 == 0 => {
            animate_toffee_quarry(tile, s, &world);
        }
        IndustryGfx::GFX_BUBBLE_CATCHER if tick_counter() & 1 == 0 => {
            animate_bubble_catcher(tile, s, &world);
        }
        IndustryGfx::GFX_POWERPLANT_SPARKS if tick_counter() & 3 == 0 => {
            animate_power_plant_sparks(tile, s, &world);
        }
        IndustryGfx::GFX_TOY_FACTORY if tick_counter() & 1 == 0 => {
            animate_toy_factory(tile, s, &world);
        }
        _ if (IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_1
            ..=IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_8)
            .contains(&gfx) =>
        {
            if tick_counter() & 3 == 0 {
                animate_plastic_fountain(tile, gfx, s, &world);
            }
        }
        _ if (IndustryGfx::GFX_OILWELL_ANIMATED_1..=IndustryGfx::GFX_OILWELL_ANIMATED_3)
            .contains(&gfx) =>
        {
            if tick_counter() & 7 == 0 {
                animate_oil_well(tile, gfx, s, &world);
            }
        }
        IndustryGfx::GFX_COAL_MINE_TOWER_ANIMATED
        | IndustryGfx::GFX_COPPER_MINE_TOWER_ANIMATED
        | IndustryGfx::GFX_GOLD_MINE_TOWER_ANIMATED => animate_mine_tower(tile, s, &world),
        _ => {}
    }
}
/// `CreateChimneySmoke`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "CreateChimneySmoke keeps the original's implicit C++ integer conversions"
)]
fn create_chimney_smoke(tile: TileIndex, map: crate::map_func::Map, world: &World<'_>) {
    let x = map.tile_x(tile).wrapping_mul(TILE_SIZE);
    let y = map.tile_y(tile).wrapping_mul(TILE_SIZE);
    let z = world.tile_max_pixel_z(tile);
    let _ = crate::effect::create_effect_vehicle(
        x.wrapping_add(15) as i32,
        y.wrapping_add(14) as i32,
        z.wrapping_add(59),
        EffectVehicleType::EV_CHIMNEY_SMOKE,
    );
}
/// `MakeIndustryTileBigger`, on the tile loop's map view `world`.
fn make_industry_tile_bigger(
    tile: TileIndex,
    map: crate::map_func::Map,
    world: &World<'_>,
    s: &Services,
) {
    let cnt = world
        .get_industry_construction_counter(tile)
        .wrapping_add(1);
    if cnt != 4 {
        world.set_industry_construction_counter(tile, cnt);
        return;
    }
    let stage = world.get_industry_construction_stage(tile).wrapping_add(1);
    world.set_industry_construction_counter(tile, 0);
    world.set_industry_construction_stage(tile, stage);
    // `TriggerIndustryTileAnimation_ConstructionStageChanged(tile, false)`.
    // SAFETY: The tile loop's live tables and industry tile, to which no reference is held.
    unsafe {
        super::trigger_industry_tile_animation(
            tile,
            IndustryAnimationTrigger::ConstructionStageChanged,
            0,
            s,
        );
    }
    if i32::from(stage) == INDUSTRY_COMPLETED {
        world.set_industry_completed(tile);
    }
    mark_tile_dirty_by_tile(s.shared(), tile);
    if !world.is_industry_completed(tile) {
        return;
    }
    let gfx = world.get_industry_gfx(tile);
    if gfx >= IndustryGfx::NEW_INDUSTRYTILEOFFSET {
        // New industries are already animated on construction.
        return;
    }
    match gfx {
        IndustryGfx::GFX_POWERPLANT_CHIMNEY => create_chimney_smoke(tile, map, world),
        IndustryGfx::GFX_OILRIG_1 => {
            // Do not require an industry tile to be after the first two GFX_OILRIG_1 tiles
            // (like the default oil rig). Do a proper check to ensure the tiles belong to
            // the same industry and based on that build the oil rig's station.
            let other = tile + map.diff(0, 1);
            if world.is_tile_type(other, TileType::MP_INDUSTRY)
                && world.get_industry_gfx(other) == IndustryGfx::GFX_OILRIG_1
                && world.get_industry_index(tile) == world.get_industry_index(other)
            {
                // SAFETY: The station command table lives for the process; no borrow
                // is held across the call.
                unsafe { crate::station_cmd::build_oil_rig((s.shared().station_commands)(), tile) };
            }
        }
        IndustryGfx::GFX_TOY_FACTORY
        | IndustryGfx::GFX_BUBBLE_CATCHER
        | IndustryGfx::GFX_TOFFEE_QUARRY => {
            world.set_animation_frame(tile, 0);
            world.set_industry_animation_loop(tile, 0);
        }
        _ if (IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_1
            ..=IndustryGfx::GFX_PLASTIC_FOUNTAIN_ANIMATED_8)
            .contains(&gfx) =>
        {
            add_animated_tile(tile, false);
        }
        _ => {}
    }
}
/// `TileLoopIndustry_BubbleGenerator`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "TileLoopIndustry_BubbleGenerator keeps the original's implicit C++ integer conversions"
)]
fn tile_loop_industry_bubble_generator(tile: TileIndex, s: &Services, map: crate::map_func::Map) {
    const BUBBLE_SPAWN_LOCATION: [[i8; 4]; 3] =
        [[11, 0, -4, -14], [-4, -10, -4, 1], [49, 59, 60, 65]];
    ambient_sound(tile, SoundFx::SND_2E_BUBBLE_GENERATOR, s);
    let dir = (random_func::random() & 3) as usize;
    let v = crate::effect::create_effect_vehicle_above(
        map.tile_x(tile)
            .wrapping_mul(TILE_SIZE)
            .wrapping_add(i32::from(BUBBLE_SPAWN_LOCATION[0][dir]) as u32) as i32,
        map.tile_y(tile)
            .wrapping_mul(TILE_SIZE)
            .wrapping_add(i32::from(BUBBLE_SPAWN_LOCATION[1][dir]) as u32) as i32,
        i32::from(BUBBLE_SPAWN_LOCATION[2][dir]),
        EffectVehicleType::EV_BUBBLE,
    );
    if let Some(v) = v {
        v.set_animation_substate(dir as u8);
    }
}
/// `TileLoop_Industry`, with the tile-loop batch's industry tables.
///
/// # Safety
/// Live map tile. Water can destroy its industry, so no owner is resolved until
/// the source's post-water type recheck. Later callbacks retain no Rust borrow.
/// Any reached water command uses the caller's live, independent stack result context.
#[allow(
    clippy::cast_possible_wrap,
    reason = "TileLoop_Industry keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "TileLoop_Industry is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
pub(crate) unsafe fn tile_loop(
    tile: TileIndex,
    map: crate::map_func::Map,
    services: &crate::tile_loop::IndustryServices,
) {
    // SAFETY: The batch's table lives for the process.
    let prod = unsafe { &*services.production };
    let world = World::new(prod.shared());
    if world.is_tile_on_water(tile) {
        let water = unsafe { &*(prod.shared().water_services)() };
        crate::water::tile_loop_water_at(&crate::water::Flood::new(&world, water), tile);
    }
    // Normally this doesn't happen, but if an industry NewGRF is removed an industry that
    // was previously build on water can now be flooded. If this happens the tile is no
    // longer an industry tile after returning from TileLoop_Water.
    if !world.is_tile_type(tile, TileType::MP_INDUSTRY) {
        return;
    }
    let industry = super::get_by_tile(&world.types, tile);
    // SAFETY: The caller's live tables and industry, to which no reference is held.
    unsafe {
        super::trigger_industry_tile_randomisation(
            tile,
            IndustryRandomTrigger::TileLoop,
            industry,
            prod,
        );
    };
    if !world.is_industry_completed(tile) {
        make_industry_tile_bigger(tile, map, &world, prod);
        return;
    }
    if crate::session::game_mode() == GameMode::GM_EDITOR {
        return;
    }
    // SAFETY: The live industry of the tile.
    if unsafe { super::transport_industry_goods(super::get_by_tile(&world.types, tile), prod) } {
        let industry = super::get_by_tile(&world.types, tile);
        // SAFETY: The caller's live tables and industry, to which no reference is held.
        if !unsafe {
            super::trigger_industry_animation(
                industry,
                IndustryAnimationTrigger::CargoDistributed,
                map.size_x(),
                prod,
            )
        } {
            let gfx = world.get_industry_gfx(tile);
            // SAFETY: A tile spec is a live record of the process-lifetime table.
            let newgfx = IndustryGfx::from_base(u16::from(unsafe {
                (*get_industry_tile_spec(gfx)).anim_production
            }));
            if newgfx != IndustryGfx::INDUSTRYTILE_NOANIM {
                world.reset_industry_construction_stage(tile);
                world.set_industry_completed(tile);
                world.set_industry_gfx(tile, newgfx);
                mark_tile_dirty_by_tile(prod.shared(), tile);
                return;
            }
        }
    }
    // SAFETY: The caller's live tables and industry tile, to which no reference is held.
    if unsafe {
        super::trigger_industry_tile_animation(tile, IndustryAnimationTrigger::TileLoop, 0, prod)
    } {
        return;
    }
    let gfx = world.get_industry_gfx(tile);
    // SAFETY: A tile spec is a live record of the process-lifetime table.
    let newgfx = IndustryGfx::from_base(u16::from(unsafe {
        (*get_industry_tile_spec(gfx)).anim_next
    }));
    if newgfx != IndustryGfx::INDUSTRYTILE_NOANIM {
        world.reset_industry_construction_stage(tile);
        world.set_industry_gfx(tile, newgfx);
        mark_tile_dirty_by_tile(prod.shared(), tile);
        return;
    }
    let mut gfx = world.get_industry_gfx(tile);
    match gfx {
        IndustryGfx::GFX_COAL_MINE_TOWER_NOT_ANIMATED
        | IndustryGfx::GFX_COPPER_MINE_TOWER_NOT_ANIMATED
        | IndustryGfx::GFX_GOLD_MINE_TOWER_NOT_ANIMATED => {
            if tick_counter() & 0x400 == 0 && random_func::chance16(1, 2) {
                gfx = match gfx {
                    IndustryGfx::GFX_COAL_MINE_TOWER_NOT_ANIMATED => {
                        IndustryGfx::GFX_COAL_MINE_TOWER_ANIMATED
                    }
                    IndustryGfx::GFX_COPPER_MINE_TOWER_NOT_ANIMATED => {
                        IndustryGfx::GFX_COPPER_MINE_TOWER_ANIMATED
                    }
                    _ => IndustryGfx::GFX_GOLD_MINE_TOWER_ANIMATED,
                };
                world.set_industry_gfx(tile, gfx);
                world.set_animation_frame(tile, 0x80);
                add_animated_tile(tile, true);
            }
        }
        IndustryGfx::GFX_OILWELL_NOT_ANIMATED => {
            if random_func::chance16(1, 6) {
                world.set_industry_gfx(tile, IndustryGfx::GFX_OILWELL_ANIMATED_1);
                world.set_animation_frame(tile, 0);
                add_animated_tile(tile, true);
            }
        }
        IndustryGfx::GFX_COAL_MINE_TOWER_ANIMATED
        | IndustryGfx::GFX_COPPER_MINE_TOWER_ANIMATED
        | IndustryGfx::GFX_GOLD_MINE_TOWER_ANIMATED => {
            if tick_counter() & 0x400 == 0 {
                gfx = match gfx {
                    IndustryGfx::GFX_COAL_MINE_TOWER_ANIMATED => {
                        IndustryGfx::GFX_COAL_MINE_TOWER_NOT_ANIMATED
                    }
                    IndustryGfx::GFX_COPPER_MINE_TOWER_ANIMATED => {
                        IndustryGfx::GFX_COPPER_MINE_TOWER_NOT_ANIMATED
                    }
                    _ => IndustryGfx::GFX_GOLD_MINE_TOWER_NOT_ANIMATED,
                };
                world.set_industry_gfx(tile, gfx);
                world.set_industry_completed(tile);
                world.set_industry_construction_stage(tile, 3);
                delete_animated_tile(tile);
                mark_tile_dirty_by_tile(prod.shared(), tile);
            }
        }
        IndustryGfx::GFX_POWERPLANT_SPARKS => {
            if random_func::chance16(1, 3) {
                ambient_sound(tile, SoundFx::SND_0C_POWER_STATION, prod);
                add_animated_tile(tile, true);
            }
        }
        IndustryGfx::GFX_COPPER_MINE_CHIMNEY => {
            let _ = crate::effect::create_effect_vehicle_above(
                map.tile_x(tile).wrapping_mul(TILE_SIZE).wrapping_add(6) as i32,
                map.tile_y(tile).wrapping_mul(TILE_SIZE).wrapping_add(6) as i32,
                43,
                EffectVehicleType::EV_COPPER_MINE_SMOKE,
            );
        }
        IndustryGfx::GFX_TOY_FACTORY => {
            let i = super::get_by_tile(&world.types, tile);
            // SAFETY: A live industry under the game-state mutex; one field-sized load.
            let delivered = unsafe { (*i).was_cargo_delivered };
            if delivered != 0 {
                // SAFETY: A live industry under the game-state mutex; one field-sized store.
                unsafe { (*i).was_cargo_delivered = 0 };
                world.set_industry_animation_loop(tile, 0);
                add_animated_tile(tile, true);
            }
        }
        IndustryGfx::GFX_BUBBLE_GENERATOR => tile_loop_industry_bubble_generator(tile, prod, map),
        IndustryGfx::GFX_TOFFEE_QUARRY => add_animated_tile(tile, true),
        IndustryGfx::GFX_SUGAR_MINE_SIEVE if random_func::chance16(1, 3) => {
            add_animated_tile(tile, true);
        }
        _ => {}
    }
}

/// `AddAcceptedCargo_Industry`.
///
/// # Safety
/// Live industry tile; immutable specs outlive the call. Resolver callbacks retain no
/// owner borrow; each final membership test reads the current accepted list at its
/// source point.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "AddAcceptedCargo_Industry keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn add_accepted_cargo_industry(
    tile: TileIndex,
    acceptance: &mut CargoArray,
    always_accepted: &mut CargoTypes,
    t: &TileServices,
) {
    let world = World::new(t.shared());
    let gfx = world.get_industry_gfx(tile);
    let itspec = get_industry_tile_spec(gfx);
    let ind = super::get_by_tile(&world.types, tile);
    // Starting point for acceptance.
    let mut info = unsafe {
        TileAcceptance {
            cargo: (*itspec).accepts_cargo,
            amount: (*itspec).acceptance,
            accepts_all: IndustryTileSpecialFlags::from_base((*itspec).special_flags)
                .test(IndustryTileSpecialFlag::AcceptsAllCargo),
            accepts_callback: IndustryTileCallbackMasks::from_base((*itspec).callback_mask)
                .test(IndustryTileCallbackMask::AcceptCargo),
            amount_callback: IndustryTileCallbackMasks::from_base((*itspec).callback_mask)
                .test(IndustryTileCallbackMask::CargoAcceptance),
        }
    };
    if info.accepts_all {
        // Copy all accepted cargoes from industry itself.
        for n in 0..super::accepted_count(ind) {
            // SAFETY: A live slot of a live industry, under the game-state mutex; one
            // field-sized load.
            let cargo = unsafe { (*super::accepted(ind, n)).cargo };
            // Not found, insert
            let Some(pos) = info
                .cargo
                .iter()
                .position(|&c| CargoType::from_base(c) == cargo)
                .or_else(|| {
                    info.cargo
                        .iter()
                        .position(|&c| CargoType::from_base(c) == CargoType::INVALID_CARGO)
                })
            else {
                // nowhere to place, give up on this one
                continue;
            };
            info.cargo[pos] = cargo.base();
            info.amount[pos] = info.amount[pos].wrapping_add(8);
        }
    }
    if info.accepts_callback {
        // Try callback for accepts list, if success override all existing accepts.
        let res = t.tile_callback(&world, tile, gfx, CallbackID::CBID_INDTILE_ACCEPT_CARGO);
        if res != CALLBACK_FAILED {
            info.cargo.fill(CargoType::INVALID_CARGO.base());
            for i in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                info.cargo[i] = crate::cargo_registry::get_cargo_translation(
                    gb(u32::from(res), (i * 5) as u8, 5) as u8,
                    // SAFETY: A spec's file is live until the loader's next reset.
                    unsafe {
                        crate::newgrf::GRFFileRef::of(
                            t.shared(),
                            (*itspec).grf_prop.props.grffile.cast(),
                        )
                    },
                    false,
                )
                .base();
            }
        }
    }
    if info.amount_callback {
        // Try callback for acceptance list, if success override all existing acceptance.
        let res = t.tile_callback(&world, tile, gfx, CallbackID::CBID_INDTILE_CARGO_ACCEPTANCE);
        if res != CALLBACK_FAILED {
            info.amount.fill(0);
            for i in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                info.amount[i] = gb(u32::from(res), (i * 4) as u8, 4) as i8;
            }
        }
    }
    for i in 0..INDUSTRY_NUM_INPUTS {
        let cargo = CargoType::from_base(info.cargo[i]);
        let amount = info.amount[i];
        // Work only with valid cargoes.
        if !is_valid_cargo_type(cargo) || amount <= 0 {
            continue;
        }
        // Add accepted cargo.
        let entry = &mut acceptance[usize::from(cargo.base())];
        *entry = entry.wrapping_add(amount as u32);
        // Maybe set 'always accepted' bit (if it's not set already).
        if always_accepted.has_bit(cargo) {
            continue;
        }
        // Test whether the industry itself accepts the cargo type.
        // SAFETY: A live industry under the game-state mutex; the callee keeps no reference to
        // it.
        if unsafe { super::accepts_cargo(ind, cargo) } {
            continue;
        }
        // If the industry itself doesn't accept this cargo, set 'always accepted' bit.
        always_accepted.set_bit(cargo);
    }
}

#[repr(C)]
pub struct TilePolicyServices {
    pub object_in_way: unsafe extern "C" fn(*mut IndustryCost, *const SpecHandle),
    pub command_checks: *const crate::services::CommandServices,
}
/// `ClearTile_Industry`.
///
/// # Safety
/// Live tile and native stack result. Event and destruction callbacks may reenter;
/// immutable specs remain live after owner destruction, with no owner borrow held.
pub(crate) unsafe fn clear_tile_industry(
    out: *mut IndustryCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    tiles: *const TileServices,
    policy: *const TilePolicyServices,
    costs: *const CommandCostServices,
) {
    let (tiles, policy, costs) = unsafe { (&*tiles, &*policy, &*costs) };
    let world = World::new(tiles.shared());
    let i = super::get_by_tile(&world.types, tile);
    // SAFETY: A live industry under the game-state mutex; one field-sized load.
    let indspec = get_industry_spec(unsafe { (*i).r#type });
    // water can destroy industries
    // in editor you can bulldoze industries
    // with magic_bulldozer cheat you can destroy industries
    // (area around OILRIG is water, so water shouldn't flood it
    if (current_company() != Owner::OWNER_WATER
        && crate::session::game_mode() != GameMode::GM_EDITOR
        && !crate::cheat::magic_bulldozer())
        || flags.test(DoCommandFlag::Auto)
        || (current_company() == Owner::OWNER_WATER
            && (IndustryBehaviours::from_base(unsafe { (*indspec).behaviour })
                .test(IndustryBehaviour::BuiltOnWater)
                || has_bit(
                    // SAFETY: A tile spec is a live record of the process-lifetime table.
                    unsafe {
                        (*get_industry_tile_spec(world.get_industry_gfx(tile))).slopes_refused
                    },
                    5,
                )))
    {
        if flags.test(DoCommandFlag::Auto) {
            unsafe { (policy.object_in_way)(out, indspec) };
        } else {
            (costs.error)(out.cast(), StringID::INVALID_STRING_ID.base());
        }
        return;
    }
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The caller's live tables and industry, to which no reference is held.
        unsafe {
            let index = super::industry_index(i);
            crate::ai::broadcast_new_event(
                &crate::script_event_types::ScriptEvent::industry_close(index),
                CompanyID::Invalid,
            );
            crate::game::new_event(&crate::script_event_types::ScriptEvent::industry_close(
                index,
            ));
            super::delete_industry(i, super::industry_services());
        }
    }
    let removal = unsafe { super::removal_cost((*indspec).removal_cost_multiplier) };
    (costs.expense_money)(
        out.cast(),
        ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
        removal,
    );
}
/// The tables `TerraformTile_Industry` reaches.
pub(crate) struct TerraformServices<'a> {
    pub shared: &'a crate::services::Services,
    pub tiles: &'a TileServices,
    pub policy: &'a TilePolicyServices,
    pub costs: &'a CommandCostServices,
}
/// Whether the leveled foundation is drawn below a `NewGRF` industry tile on a slope: what its
/// callback says, if it has the callback. `indts` is the spec of its graphics `gfx`, and `context`
/// gives the resolver table and the industry, which only the callback needs.
#[expect(unsafe_code, reason = "field-sized loads of a spec, and its live file")]
pub(super) fn draws_foundation<'a>(
    world: &World<'_>,
    indts: *const IndustryTileSpec,
    gfx: IndustryGfx,
    tile: TileIndex,
    context: impl FnOnce() -> (&'a super::resolver::ResolverServices, *mut super::Industry),
) -> bool {
    let callback = CallbackID::CBID_INDTILE_DRAW_FOUNDATIONS;
    let callback_mask = IndustryTileCallbackMasks::from_base(read_field!(indts, callback_mask));
    if !callback_mask.test(IndustryTileCallbackMask::DrawFoundations) {
        return true;
    }
    // Called to determine the type (if any) of foundation to draw for industry tile
    let (services, industry) = context();
    let callback_res = super::resolver::get_industry_tile_callback_in(
        world,
        services,
        &super::resolver::IndustryTileResolverArgs {
            callback,
            ..super::resolver::IndustryTileResolverArgs::new(gfx, tile, industry)
        },
        crate::newgrf_spritegroup::RegisterSpan::EMPTY,
    );
    if callback_res == CALLBACK_FAILED {
        return true;
    }
    let grffile = read_field!(indts, grf_prop.props.grffile).cast();
    // SAFETY: The file of a tile whose callback answered is live; the original dereferences it
    // untested.
    let grffile = unsafe { crate::newgrf::GRFFileRef::of(world.shared, grffile) };
    crate::newgrf_commons::convert_boolean_callback(grffile, callback, callback_res)
}
/// `GetFoundation_Industry`.
pub(crate) fn get_foundation_industry(
    world: &World<'_>,
    tile_procs: &TileServices,
    tile: TileIndex,
    tileh: Slope,
) -> crate::slope_type::Foundation {
    let gfx = world.get_industry_gfx(tile);

    /* For NewGRF industry tiles we might not be drawing a foundation. We need to
     * account for this, as other structures should
     * draw the wall of the foundation in this case.
     */
    if gfx >= IndustryGfx::NEW_INDUSTRYTILEOFFSET {
        let context = || {
            let industry = super::get_by_tile(&world.types, tile);
            (tile_procs.resolver(), industry)
        };
        if !draws_foundation(world, get_industry_tile_spec(gfx), gfx, tile, context) {
            return crate::slope_type::Foundation::FOUNDATION_NONE;
        }
    }
    crate::slope_func::flattening_foundation(tileh)
}
/// `TerraformTile_Industry`.
///
/// # Safety
/// Native complete cost sink and live tile. The resolver can reenter; no owner or
/// map reference survives it. `LandscapeClear` returns its original full cost.
pub(crate) unsafe fn terraform_tile_industry(
    out: *mut IndustryCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
    w: &TerraformServices<'_>,
) {
    let (shared, t, p, c) = (w.shared, w.tiles, w.policy, w.costs);
    if crate::autoslope::autoslope_enabled() {
        // We imitate here TTDP's behaviour:
        //  - Both new and old slope must not be steep.
        //  - TileMaxZ must not be changed.
        //  - Allow autoslope by default.
        //  - Disallow autoslope if callback succeeds and returns non-zero.
        let world = crate::map_func::World::new(shared);
        let tileh_old = world.tile_slope(tile);
        // TileMaxZ must not be changed. Slopes must not be steep.
        if !is_steep_slope(tileh_old)
            && !is_steep_slope(tileh_new)
            && world.tile_max_z(tile) == z_new.wrapping_add(get_slope_max_z(tileh_new))
        {
            let gfx = world.get_industry_gfx(tile);
            let itspec: *const IndustryTileSpec = get_industry_tile_spec(gfx);
            // Call callback 3C 'disable autosloping for industry tiles'.
            // SAFETY: A tile spec is a live record of the process-lifetime table.
            let allow = if unsafe {
                IndustryTileCallbackMasks::from_base((*itspec).callback_mask)
                    .test(IndustryTileCallbackMask::Autoslope)
            } {
                // If the callback fails, allow autoslope.
                let res = t.tile_callback(&world, tile, gfx, CallbackID::CBID_INDTILE_AUTOSLOPE);
                res == CALLBACK_FAILED
                    || !crate::newgrf_commons::convert_boolean_callback(
                        // SAFETY: The spec's file is live, and the original dereferences it
                        // untested.
                        unsafe {
                            crate::newgrf::GRFFileRef::of(
                                shared,
                                (*itspec).grf_prop.props.grffile.cast(),
                            )
                        },
                        CallbackID::CBID_INDTILE_AUTOSLOPE,
                        res,
                    )
            } else {
                // Allow autoslope.
                true
            };
            if allow {
                let foundation = crate::company::price(Price::PR_BUILD_FOUNDATION);
                (c.expense_money)(
                    out.cast(),
                    ExpensesType::EXPENSES_CONSTRUCTION.to_underlying(),
                    foundation,
                );
                return;
            }
        }
    }
    crate::landscape_cmd::clear_command(unsafe { &*p.command_checks }, out.cast(), tile, flags);
}

/// `GetTileDesc_Industry`.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the live industry and its spec"
)]
pub(crate) fn get_tile_desc_industry(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let i = super::get_by_tile(&world.types, tile);
    let is = super::spec_of(i);

    td.owner[0] = read_field!(i, owner);
    td.str = StringID::from_base(read_field!(is, name));
    if !world.is_industry_completed(tile) {
        td.dparam = td.str.base().into();
        td.str = STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION;
    }

    // SAFETY: A spec of the live table, which nothing writes during the call.
    if unsafe { (*is).grf_prop.has_grf_file() } {
        td.set_grf(read_field!(is, grf_prop.props.grfid));
    }
}

/// `ClickTile_Industry`.
pub(crate) fn click_tile_industry(world: &World<'_>, tile: TileIndex) -> bool {
    show_industry_view_window(world.get_industry_index(tile));
    true
}
