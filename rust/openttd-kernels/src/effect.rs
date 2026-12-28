/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `effectvehicle.cpp`: the effect vehicles' init and tick procedures, their creation, and
//! the two members `EffectVehicle` adds to `Vehicle`.
//!
//! Each effect vehicle's record owns one [`State`] through its `effect` link, allocated and
//! freed with the record. An [`EffectVehicle`] handle names the record and that state. Every
//! access to the state is one field load or store, and no reference to it
//! lives across a service call. A tick procedure that ends its effect returns false where
//! the original has `delete v; return false;`, and [`tick`], the scheduler's entry, deletes
//! the shell after the procedure returns, with nothing run in between.
#![allow(
    clippy::cast_possible_truncation,
    reason = "the original's integer stores into narrower members: progress = GB(r, 16, 3), spritenum = GB(Random(), 0, 2) + 1 and animation_state = anim_state"
)]
#![allow(
    clippy::verbose_bit_mask,
    reason = "the original's progress tests, such as (v->progress & 7) == 0"
)]

use crate::bitmath_func::gb;
use crate::effectvehicle_func::EffectVehicleType;
use crate::gfx_type::SpriteID;
use crate::industry_type::IndustryGfx;
use crate::random_func;
use crate::random_func::chance16_i;
use crate::services::Services;
use crate::settings_type::settings_client;
use crate::sound::snd_play_vehicle_fx;
use crate::sound_type::{SoundFx, SoundID};
use crate::sprite::SpriteBounds;
use crate::sprites::{
    SPR_BREAKDOWN_SMOKE_0, SPR_BREAKDOWN_SMOKE_3, SPR_BUBBLE_0, SPR_BUBBLE_GENERATE_0,
    SPR_BUBBLE_GENERATE_3, SPR_BULLDOZER_NE, SPR_CHIMNEY_SMOKE_0, SPR_CHIMNEY_SMOKE_7,
    SPR_DIESEL_SMOKE_0, SPR_DIESEL_SMOKE_5, SPR_ELECTRIC_SPARK_0, SPR_ELECTRIC_SPARK_5,
    SPR_EXPLOSION_LARGE_0, SPR_EXPLOSION_LARGE_F, SPR_EXPLOSION_SMALL_0, SPR_EXPLOSION_SMALL_B,
    SPR_SMOKE_0, SPR_SMOKE_4, SPR_STEAM_SMOKE_0, SPR_STEAM_SMOKE_4,
};
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::transparency::TransparencyOption;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_type::VehicleType;

crate::abi::shared_records! {
    fn abi_record;
    /// The members `EffectVehicle` adds to `Vehicle` (`effectvehicle_base.h`).
    #[derive(Default)]
    "OpenTTDEffectState" ["effect_state"] => pub struct EffectState {
        /// State primarily used to change the graphics/behaviour.
        pub animation_state: u16,
        /// Sub state to time the change of the graphics/behaviour.
        pub animation_substate: u8,
    }
}
/// The state an effect vehicle's record holds.
pub type State = EffectState;

/// The live [`State`] one record holds (module contract).
#[derive(Clone, Copy)]
struct StateRef(*mut State);

impl StateRef {
    /// `animation_state`.
    #[allow(unsafe_code)]
    fn animation_state(self) -> u16 {
        // SAFETY: The record's live state (module contract).
        unsafe { (*self.0).animation_state }
    }
    /// `animation_state = state`.
    #[allow(unsafe_code)]
    fn set_animation_state(self, state: u16) {
        // SAFETY: The record's live state (module contract).
        unsafe { (*self.0).animation_state = state };
    }
    /// `animation_substate`.
    #[allow(unsafe_code)]
    fn animation_substate(self) -> u8 {
        // SAFETY: The record's live state (module contract).
        unsafe { (*self.0).animation_substate }
    }
    /// `animation_substate = state`.
    #[allow(unsafe_code)]
    fn set_animation_substate(self, state: u8) {
        // SAFETY: The record's live state (module contract).
        unsafe { (*self.0).animation_substate = state };
    }
}

/// `EffectVehicle *`: the shared record of one effect vehicle and the state it holds.
#[derive(Clone, Copy)]
pub(crate) struct EffectVehicle {
    record: VehicleRef,
    owner: StateRef,
}

/// The tables an effect procedure calls: the process-wide vehicle and shared tables, or a
/// fixture's.
struct Tables<'a> {
    vehicles: &'a VehicleServices,
    shared: &'a Services,
}

impl EffectVehicle {
    /// The live effect vehicle `v` and the owner its record's link names.
    pub(crate) fn of(v: VehicleRef) -> Self {
        Self {
            record: v,
            owner: StateRef(v.effect()),
        }
    }
    /// `EffectVehicle::GetTransparencyOption`: determines the transparency option affecting the
    /// effect. Returns the transparency option, or `TO_INVALID` if none.
    pub(crate) fn get_transparency_option(self) -> TransparencyOption {
        EFFECT_PROCS[usize::from(self.record.subtype())].transparency
    }
    /// `animation_state`.
    fn animation_state(self) -> u16 {
        self.owner.animation_state()
    }
    /// `EffectVehicle::SetAnimationState`: `animation_state = state`.
    pub(crate) fn set_animation_state(self, state: u16) {
        self.owner.set_animation_state(state);
    }
    /// `animation_substate`.
    fn animation_substate(self) -> u8 {
        self.owner.animation_substate()
    }
    /// `EffectVehicle::SetAnimationSubstate`: `animation_substate = state`.
    pub(crate) fn set_animation_substate(self, state: u8) {
        self.owner.set_animation_substate(state);
    }
    /// `spritenum`.
    fn spritenum(self) -> u8 {
        self.record.spritenum()
    }
    /// `spritenum = sprite`.
    fn set_spritenum(self, sprite: u8) {
        self.record.set_spritenum(sprite);
    }
    /// `sprite_cache.sprite_seq.seq[0].sprite`.
    fn first_sprite(self) -> SpriteID {
        self.record.first_sprite()
    }
    /// `sprite_cache.sprite_seq.seq[0].sprite = sprite`.
    fn set_first_sprite(self, sprite: SpriteID) {
        self.record.set_first_sprite(sprite);
    }
    /// `sprite_cache.sprite_seq.Set(sprite)`.
    fn set_sprite_seq(self, sprite: SpriteID) {
        self.record.set_sprite_seq(sprite);
    }
    /// `UpdatePositionAndViewport()`.
    fn update_position_and_viewport(self, t: &Tables) {
        crate::vehicle::viewport::update_position_and_viewport(self.record, || t.shared.map());
    }
    /// `TileVirtXY(v->x_pos, v->y_pos)` on the entry's map, the coordinates converted to its
    /// `uint` parameters.
    fn tile_virt_xy(self, world: &crate::map_func::World) -> TileIndex {
        world.dimensions.tile_virt_xy(
            self.record.x_pos().cast_unsigned(),
            self.record.y_pos().cast_unsigned(),
        )
    }
    /// The effect vehicle's record.
    pub(crate) fn vehicle(self) -> VehicleRef {
        self.record
    }
    /// `EffectVehicle::Tick`.
    fn tick(self, t: &Tables) -> bool {
        (EFFECT_PROCS[usize::from(self.record.subtype())].tick_proc)(self, t)
    }
}

/// `IncrementSprite`: increment the sprite unless it has reached the end of the animation.
/// `last` is the last sprite of the animation. Returns true if the sprite was incremented,
/// false if the end was reached.
fn increment_sprite(v: EffectVehicle, last: SpriteID) -> bool {
    let sprite = v.first_sprite();
    if sprite == last {
        return false;
    }
    v.set_first_sprite(sprite.wrapping_add(1));
    true
}

/// `ChimneySmokeInit`.
fn chimney_smoke_init(v: EffectVehicle, _: &Tables) {
    let r = random_func::random();
    v.set_sprite_seq(SPR_CHIMNEY_SMOKE_0 + gb(r, 0, 3));
    v.record.set_progress(gb(r, 16, 3) as u8);
}

/// `ChimneySmokeTick`.
fn chimney_smoke_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress();
    if progress > 0 {
        v.record.set_progress(progress - 1);
    } else {
        let world = crate::map_func::World::new(t.shared);
        let tile = v.tile_virt_xy(&world);
        if !world.is_tile_type(tile, TileType::MP_INDUSTRY) {
            return false;
        }

        if !increment_sprite(v, SPR_CHIMNEY_SMOKE_7) {
            v.set_sprite_seq(SPR_CHIMNEY_SMOKE_0);
        }
        v.record.set_progress(7);
        v.update_position_and_viewport(t);
    }

    true
}

/// `SteamSmokeInit`.
fn steam_smoke_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_STEAM_SMOKE_0);
    v.record.set_progress(12);
}

/// `SteamSmokeTick`.
fn steam_smoke_tick(v: EffectVehicle, t: &Tables) -> bool {
    let mut moved = false;

    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);

    if (progress & 7) == 0 {
        v.record.set_z_pos(v.record.z_pos().wrapping_add(1));
        moved = true;
    }

    if (progress & 0xF) == 4 {
        if !increment_sprite(v, SPR_STEAM_SMOKE_4) {
            return false;
        }
        moved = true;
    }

    if moved {
        v.update_position_and_viewport(t);
    }

    true
}

/// `DieselSmokeInit`.
fn diesel_smoke_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_DIESEL_SMOKE_0);
    v.record.set_progress(0);
}

/// `DieselSmokeTick`.
fn diesel_smoke_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);

    if (progress & 3) == 0 {
        v.record.set_z_pos(v.record.z_pos().wrapping_add(1));
        v.update_position_and_viewport(t);
    } else if (progress & 7) == 1 {
        if !increment_sprite(v, SPR_DIESEL_SMOKE_5) {
            return false;
        }
        v.update_position_and_viewport(t);
    }

    true
}

/// `ElectricSparkInit`.
fn electric_spark_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_ELECTRIC_SPARK_0);
    v.record.set_progress(1);
}

/// `ElectricSparkTick`.
fn electric_spark_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress();
    if progress < 2 {
        v.record.set_progress(progress + 1);
    } else {
        v.record.set_progress(0);

        if !increment_sprite(v, SPR_ELECTRIC_SPARK_5) {
            return false;
        }
        v.update_position_and_viewport(t);
    }

    true
}

/// `SmokeInit`.
fn smoke_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_SMOKE_0);
    v.record.set_progress(12);
}

/// `SmokeTick`.
fn smoke_tick(v: EffectVehicle, t: &Tables) -> bool {
    let mut moved = false;

    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);

    if (progress & 3) == 0 {
        v.record.set_z_pos(v.record.z_pos().wrapping_add(1));
        moved = true;
    }

    if (progress & 0xF) == 4 {
        if !increment_sprite(v, SPR_SMOKE_4) {
            return false;
        }
        moved = true;
    }

    if moved {
        v.update_position_and_viewport(t);
    }

    true
}

/// `ExplosionLargeInit`.
fn explosion_large_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_EXPLOSION_LARGE_0);
    v.record.set_progress(0);
}

/// `ExplosionLargeTick`.
fn explosion_large_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);
    if (progress & 3) == 0 {
        if !increment_sprite(v, SPR_EXPLOSION_LARGE_F) {
            return false;
        }
        v.update_position_and_viewport(t);
    }

    true
}

/// `BreakdownSmokeInit`.
fn breakdown_smoke_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_BREAKDOWN_SMOKE_0);
    v.record.set_progress(0);
}

/// `BreakdownSmokeTick`.
fn breakdown_smoke_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);
    if (progress & 7) == 0 {
        if !increment_sprite(v, SPR_BREAKDOWN_SMOKE_3) {
            v.set_sprite_seq(SPR_BREAKDOWN_SMOKE_0);
        }
        v.update_position_and_viewport(t);
    }

    let animation_state = v.animation_state().wrapping_sub(1);
    v.set_animation_state(animation_state);
    if animation_state == 0 {
        return false;
    }

    true
}

/// `ExplosionSmallInit`.
fn explosion_small_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_EXPLOSION_SMALL_0);
    v.record.set_progress(0);
}

/// `ExplosionSmallTick`.
fn explosion_small_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);
    if (progress & 3) == 0 {
        if !increment_sprite(v, SPR_EXPLOSION_SMALL_B) {
            return false;
        }
        v.update_position_and_viewport(t);
    }

    true
}

/// `BulldozerInit`.
fn bulldozer_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_BULLDOZER_NE);
    v.record.set_progress(0);
    v.set_animation_state(0);
    v.set_animation_substate(0);
}

/// `BulldozerMovement`, whose `direction:2`, `image:2` and `duration:3` bit fields are
/// whole bytes here.
struct BulldozerMovement {
    direction: u8,
    image: u8,
    duration: u8,
}

/// `_bulldozer_movement`.
static BULLDOZER_MOVEMENT: [BulldozerMovement; 20] = {
    const fn m(direction: u8, image: u8, duration: u8) -> BulldozerMovement {
        BulldozerMovement {
            direction,
            image,
            duration,
        }
    }
    [
        m(0, 0, 4),
        m(3, 3, 4),
        m(2, 2, 7),
        m(0, 2, 7),
        m(1, 1, 3),
        m(2, 2, 7),
        m(0, 2, 7),
        m(1, 1, 3),
        m(2, 2, 7),
        m(0, 2, 7),
        m(3, 3, 6),
        m(2, 2, 6),
        m(1, 1, 7),
        m(3, 1, 7),
        m(0, 0, 3),
        m(1, 1, 7),
        m(3, 1, 7),
        m(0, 0, 3),
        m(1, 1, 7),
        m(3, 1, 7),
    ]
};

/// An `_inc_by_dir` entry.
struct IncByDir {
    x: i8,
    y: i8,
}

/// `_inc_by_dir`.
static INC_BY_DIR: [IncByDir; 4] = [
    IncByDir { x: -1, y: 0 },
    IncByDir { x: 0, y: 1 },
    IncByDir { x: 1, y: 0 },
    IncByDir { x: 0, y: -1 },
];

/// `BulldozerTick`.
fn bulldozer_tick(v: EffectVehicle, t: &Tables) -> bool {
    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);
    if (progress & 7) == 0 {
        let b = &BULLDOZER_MOVEMENT[usize::from(v.animation_state())];

        v.set_sprite_seq(SPR_BULLDOZER_NE + SpriteID::from(b.image));

        let inc = &INC_BY_DIR[usize::from(b.direction)];
        v.record
            .set_x_pos(v.record.x_pos().wrapping_add(i32::from(inc.x)));
        v.record
            .set_y_pos(v.record.y_pos().wrapping_add(i32::from(inc.y)));

        let animation_substate = v.animation_substate().wrapping_add(1);
        v.set_animation_substate(animation_substate);
        if animation_substate >= b.duration {
            v.set_animation_substate(0);
            let animation_state = v.animation_state().wrapping_add(1);
            v.set_animation_state(animation_state);
            if usize::from(animation_state) == BULLDOZER_MOVEMENT.len() {
                return false;
            }
        }
        v.update_position_and_viewport(t);
    }

    true
}

/// `BubbleInit`.
fn bubble_init(v: EffectVehicle, _: &Tables) {
    v.set_sprite_seq(SPR_BUBBLE_GENERATE_0);
    v.set_spritenum(0);
    v.record.set_progress(0);
}

/// `BubbleMovement`, whose signed `x:4`, `y:4` and `z:4` and unsigned `image:4` bit fields
/// are whole bytes here.
#[derive(Clone, Copy)]
struct BubbleMovement {
    x: i8,
    y: i8,
    z: i8,
    image: u8,
}

/// `MK(x, y, z, i)`.
const fn mk(x: i8, y: i8, z: i8, i: u8) -> BubbleMovement {
    BubbleMovement { x, y, z, image: i }
}
/// `ME(i)`: the end of a movement, whose `x` says what follows.
const fn me(i: i8) -> BubbleMovement {
    BubbleMovement {
        x: i,
        y: 4,
        z: 0,
        image: 0,
    }
}

/// `_bubble_float_sw`.
static BUBBLE_FLOAT_SW: [BubbleMovement; 5] = [
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 2),
    me(1),
];

/// `_bubble_float_ne`.
static BUBBLE_FLOAT_NE: [BubbleMovement; 5] = [
    mk(0, 0, 1, 0),
    mk(-1, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(-1, 0, 1, 2),
    me(1),
];

/// `_bubble_float_se`.
static BUBBLE_FLOAT_SE: [BubbleMovement; 5] = [
    mk(0, 0, 1, 0),
    mk(0, 1, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 1, 1, 2),
    me(1),
];

/// `_bubble_float_nw`.
static BUBBLE_FLOAT_NW: [BubbleMovement; 5] = [
    mk(0, 0, 1, 0),
    mk(0, -1, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, -1, 1, 2),
    me(1),
];

/// `_bubble_burst`.
static BUBBLE_BURST: [BubbleMovement; 5] = [
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 7),
    mk(0, 0, 1, 8),
    mk(0, 0, 1, 9),
    me(0),
];

/// `_bubble_absorb`.
static BUBBLE_ABSORB: [BubbleMovement; 85] = [
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(0, 0, 1, 1),
    mk(2, 1, 3, 0),
    mk(1, 1, 3, 1),
    mk(2, 1, 3, 0),
    mk(1, 1, 3, 2),
    mk(2, 1, 3, 0),
    mk(1, 1, 3, 1),
    mk(2, 1, 3, 0),
    mk(1, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 2),
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 1),
    mk(0, 0, 1, 0),
    mk(1, 0, 1, 2),
    me(2),
    mk(0, 0, 0, 0xA),
    mk(0, 0, 0, 0xB),
    mk(0, 0, 0, 0xC),
    mk(0, 0, 0, 0xD),
    mk(0, 0, 0, 0xE),
    me(0),
];

/// `_bubble_movement`.
static BUBBLE_MOVEMENT: [&[BubbleMovement]; 6] = [
    &BUBBLE_FLOAT_SW,
    &BUBBLE_FLOAT_NE,
    &BUBBLE_FLOAT_SE,
    &BUBBLE_FLOAT_NW,
    &BUBBLE_BURST,
    &BUBBLE_ABSORB,
];

/// `BubbleTick`.
fn bubble_tick(v: EffectVehicle, t: &Tables) -> bool {
    let mut anim_state: u32;

    let progress = v.record.progress().wrapping_add(1);
    v.record.set_progress(progress);
    if (progress & 3) != 0 {
        return true;
    }

    let mut spritenum = v.spritenum();
    if spritenum == 0 {
        let sprite = v.first_sprite().wrapping_add(1);
        v.set_first_sprite(sprite);
        if sprite < SPR_BUBBLE_GENERATE_3 {
            v.update_position_and_viewport(t);
            return true;
        }
        spritenum = if v.animation_substate() != 0 {
            (gb(random_func::random(), 0, 2) + 1) as u8
        } else {
            6
        };
        v.set_spritenum(spritenum);
        anim_state = 0;
    } else {
        anim_state = u32::from(v.animation_state()) + 1;
    }

    let b = &BUBBLE_MOVEMENT[usize::from(spritenum) - 1][anim_state as usize];

    if b.y == 4 && b.x == 0 {
        return false;
    }

    if b.y == 4 && b.x == 1 {
        if v.record.z_pos() > 180 || chance16_i(1, 96, random_func::random()) {
            spritenum = 5;
            v.set_spritenum(spritenum);
            if settings_client().sound.ambient.get() {
                snd_play_vehicle_fx(
                    SoundID::from(SoundFx::SND_2F_BUBBLE_GENERATOR_FAIL),
                    v.record,
                );
            }
        }
        anim_state = 0;
    }

    if b.y == 4 && b.x == 2 {
        anim_state += 1;
        if settings_client().sound.ambient.get() {
            snd_play_vehicle_fx(
                SoundID::from(SoundFx::SND_31_BUBBLE_GENERATOR_SUCCESS),
                v.record,
            );
        }

        let world = crate::map_func::World::new(t.shared);
        let tile = v.tile_virt_xy(&world);
        if world.is_tile_type(tile, TileType::MP_INDUSTRY)
            && world.get_industry_gfx(tile) == IndustryGfx::GFX_BUBBLE_CATCHER
        {
            crate::animated_tile::add_animated_tile(tile, true);
        }
    }

    v.set_animation_state(anim_state as u16);
    let b = &BUBBLE_MOVEMENT[usize::from(spritenum) - 1][anim_state as usize];

    v.record
        .set_x_pos(v.record.x_pos().wrapping_add(i32::from(b.x)));
    v.record
        .set_y_pos(v.record.y_pos().wrapping_add(i32::from(b.y)));
    v.record
        .set_z_pos(v.record.z_pos().wrapping_add(i32::from(b.z)));
    v.set_sprite_seq(SPR_BUBBLE_0 + SpriteID::from(b.image));

    v.update_position_and_viewport(t);

    true
}

/// `EffectProcs`: the procedures and the transparency option of one effect vehicle type.
struct EffectProcs {
    /// Function to initialise an effect vehicle after construction.
    init_proc: fn(EffectVehicle, &Tables),
    /// Functions for controlling effect vehicles at each tick.
    tick_proc: fn(EffectVehicle, &Tables) -> bool,
    /// Transparency option affecting the effect.
    transparency: TransparencyOption,
}

/// Per-`EffectVehicleType` handling.
static EFFECT_PROCS: [EffectProcs; EffectVehicleType::EV_END.to_underlying() as usize] = {
    const fn p(
        init_proc: fn(EffectVehicle, &Tables),
        tick_proc: fn(EffectVehicle, &Tables) -> bool,
        transparency: TransparencyOption,
    ) -> EffectProcs {
        EffectProcs {
            init_proc,
            tick_proc,
            transparency,
        }
    }
    [
        p(
            chimney_smoke_init,
            chimney_smoke_tick,
            TransparencyOption::TO_INDUSTRIES,
        ), // EV_CHIMNEY_SMOKE
        p(
            steam_smoke_init,
            steam_smoke_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_STEAM_SMOKE
        p(
            diesel_smoke_init,
            diesel_smoke_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_DIESEL_SMOKE
        p(
            electric_spark_init,
            electric_spark_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_ELECTRIC_SPARK
        p(smoke_init, smoke_tick, TransparencyOption::TO_INVALID), // EV_CRASH_SMOKE
        p(
            explosion_large_init,
            explosion_large_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_EXPLOSION_LARGE
        p(
            breakdown_smoke_init,
            breakdown_smoke_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_BREAKDOWN_SMOKE
        p(
            explosion_small_init,
            explosion_small_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_EXPLOSION_SMALL
        p(
            bulldozer_init,
            bulldozer_tick,
            TransparencyOption::TO_INVALID,
        ), // EV_BULLDOZER
        p(bubble_init, bubble_tick, TransparencyOption::TO_INDUSTRIES), // EV_BUBBLE
        p(smoke_init, smoke_tick, TransparencyOption::TO_INVALID), // EV_BREAKDOWN_SMOKE_AIRCRAFT
        p(smoke_init, smoke_tick, TransparencyOption::TO_INDUSTRIES), // EV_COPPER_MINE_SMOKE
    ]
};

/// `EffectVehicle::UpdateDeltaXY`.
pub(crate) fn update_delta_xy(v: VehicleRef) {
    v.set_bounds(SpriteBounds::new([0, 0, 0], [1, 1, 1]));
}

/// The tables creation and an effect's procedures call. `src/vehicle.cpp` binds the process-wide table.
#[repr(C)]
pub struct CreationServices {
    shared: &'static Services,
    vehicles: &'static VehicleServices,
}
static CREATION: std::sync::atomic::AtomicPtr<CreationServices> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
/// Bind the process-wide creation services, returning the previous binding.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_effect_bind(
    services: *const CreationServices,
) -> *const CreationServices {
    CREATION
        .swap(services.cast_mut(), std::sync::atomic::Ordering::AcqRel)
        .cast_const()
}
#[allow(unsafe_code)]
fn creation() -> &'static CreationServices {
    // SAFETY: The bound table is immutable and outlives every creation.
    unsafe { &*CREATION.load(std::sync::atomic::Ordering::Acquire) }
}

/// `CreateEffectVehicle`: create an effect vehicle at a particular location (`x`, `y`, `z`)
/// of the given `type`. Returns the effect vehicle, or `None` where the original returns
/// `nullptr`.
pub(crate) fn create_effect_vehicle(
    x: i32,
    y: i32,
    z: i32,
    r#type: EffectVehicleType,
) -> Option<EffectVehicle> {
    let services = creation();
    let tables = Tables {
        vehicles: services.vehicles,
        shared: services.shared,
    };
    if !crate::vehicle_base::can_allocate_item(tables.shared, 1) {
        return None;
    }

    let v = EffectVehicle::of((tables.vehicles.new_vehicle)(VehicleType::VEH_EFFECT));
    v.record.set_subtype(r#type.to_underlying());
    v.record.set_x_pos(x);
    v.record.set_y_pos(y);
    v.record.set_z_pos(z);
    v.record.set_tile(TileIndex::from_base(0));
    crate::vehicle_base::update_delta_xy(tables.vehicles, v.record);
    v.record
        .set_vehstatus(crate::vehicle_base::VehStates::from_element(
            crate::vehicle_base::VehState::Unclickable,
        ));

    (EFFECT_PROCS[usize::from(r#type.to_underlying())].init_proc)(v, &tables);

    v.update_position_and_viewport(&tables);

    Some(v)
}

/// `CreateEffectVehicleAbove`: create an effect vehicle above a particular location; `z`
/// is the offset from the ground.
pub(crate) fn create_effect_vehicle_above(
    x: i32,
    y: i32,
    z: i32,
    r#type: EffectVehicleType,
) -> Option<EffectVehicle> {
    let shared = creation().shared;
    let world = crate::map_func::World::new(shared);
    let safe_x = crate::math::clamp(
        x,
        0,
        world
            .dimensions
            .max_x()
            .wrapping_mul(TILE_SIZE)
            .cast_signed(),
    );
    let safe_y = crate::math::clamp(
        y,
        0,
        crate::map_func::Map::max_y(world.size_y())
            .wrapping_mul(TILE_SIZE)
            .cast_signed(),
    );
    create_effect_vehicle(
        x,
        y,
        crate::movement::get_slope_pixel_z(shared, safe_x, safe_y, false).wrapping_add(z),
        r#type,
    )
}

/// `CreateEffectVehicleRel`: create an effect vehicle above a particular vehicle `v`; `x`,
/// `y` and `z` are the offsets to the vehicle.
pub(crate) fn create_effect_vehicle_rel(
    v: VehicleRef,
    x: i32,
    y: i32,
    z: i32,
    r#type: EffectVehicleType,
) -> Option<EffectVehicle> {
    create_effect_vehicle(
        v.x_pos().wrapping_add(x),
        v.y_pos().wrapping_add(y),
        v.z_pos().wrapping_add(z),
        r#type,
    )
}

/// `CreateEffectVehicleAbove`, for `src/effectvehicle.cpp`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_effect_create_above(
    x: i32,
    y: i32,
    z: i32,
    r#type: u8,
) -> Option<VehicleRef> {
    create_effect_vehicle_above(x, y, z, EffectVehicleType::from_underlying(r#type))
        .map(EffectVehicle::vehicle)
}

/// `EffectVehicle::Tick`, for the scheduler's dispatch over a live effect vehicle: where the
/// procedure ends the effect, the original's `delete v; return false;`.
pub(crate) fn tick(v: VehicleRef, vehicles: &VehicleServices, shared: &Services) -> bool {
    let t = Tables { vehicles, shared };
    if EffectVehicle::of(v).tick(&t) {
        return true;
    }
    crate::vehicle::lifecycle::delete_vehicle(v, t.vehicles);
    false
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDEffectCreationServices" ["probe"] => CreationServices {
        shared,
        vehicles,
    };
}

/// Bind the process-wide creation table for a test in a child process.
#[cfg(test)]
pub(crate) fn bind_for_test(
    shared: &'static crate::services::Services,
    vehicles: &'static VehicleServices,
) {
    openttd_rust_effect_bind(crate::test_kit::leak(CreationServices { shared, vehicles }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animated_tile_map::AnimatedTileState;
    use crate::map_func::fixture::TestMap;
    use crate::random_func::testing::GAME;
    use crate::sound::testing::{heard, id, listen};
    use crate::vehicle::viewport::testing::{Entry, bind_with_screen, observe_updates};
    use crate::vehicle_base::VehicleRecord;
    use std::cell::RefCell;

    /// What one test's services observed.
    #[derive(Default)]
    struct Observed {
        /// The tiles marked dirty.
        dirty: Vec<u32>,
        /// The number of viewport updates.
        viewports: u32,
    }
    thread_local! {
        static OBSERVED: RefCell<Observed> = RefCell::default();
    }
    fn observe<R>(f: impl FnOnce(&mut Observed) -> R) -> R {
        OBSERVED.with(|o| f(&mut o.borrow_mut()))
    }

    fn mark_dirty(tile: TileIndex) {
        observe(|o| o.dirty.push(tile.base()));
    }
    fn see_update(entry: Entry, _: VehicleRef) {
        if entry == (Entry::UpdatePlace { dirty: true }) {
            observe(|o| o.viewports += 1);
        }
    }
    fn resolver() -> *const crate::newgrf_vehicle::Services {
        &crate::newgrf_vehicle::TEST_TABLE
    }

    /// A 64 by 64 map of clear tiles, installed for this thread, with `industry` the one
    /// industry tile, a bubble catcher, and the tables a procedure calls over it. Every tile
    /// holds the catcher's gfx, so that only the tile's type tells the catcher.
    fn tables(industry: Option<u32>) -> Tables<'static> {
        let mut map = TestMap::new(6, 6);
        let catcher = u8::try_from(IndustryGfx::GFX_BUBBLE_CATCHER.base()).unwrap();
        if let Some(tile) = industry {
            map.set_tile_type(TileIndex::from_base(tile), TileType::MP_INDUSTRY);
        }
        for tile in 0..64 * 64 {
            let tile = TileIndex::from_base(tile);
            map.set_m5(tile, catcher);
            // An animation start leaves the process-wide list as it is.
            map.set_m6(tile, AnimatedTileState::Deleted.to_underlying());
        }
        tables_over_the_map()
    }
    /// The tables a procedure calls over this thread's map.
    fn tables_over_the_map() -> Tables<'static> {
        let mut shared = crate::services::fixture();
        shared.map = crate::map_func::fixture::statics();
        crate::viewport::testing::observe_marks(mark_dirty);
        bind_with_screen();
        observe_updates(see_update);
        // `GetSlopePixelZ` reaches the map through the movement table's shared one.
        shared.movement = Box::leak(Box::new(crate::movement::MovementServices {
            shared: Box::leak(Box::new(shared)),
            ..crate::test_tables::MOVEMENT
        }));
        Tables {
            vehicles: Box::leak(Box::new(VehicleServices {
                newgrf: resolver(),
                ..crate::test_tables::VEHICLE
            })),
            shared: Box::leak(Box::new(shared)),
        }
    }

    /// A bubble at (`x`, `y`, `z`) at a progress that moves it on this tick, whose next
    /// movement entry is `_bubble_movement[spritenum - 1][animation_state + 1]`.
    fn bubble(x: i32, y: i32, z: i32, spritenum: u8, animation_state: u16) -> EffectVehicle {
        let v = effect(EffectVehicleType::EV_BUBBLE, SPR_BUBBLE_0, 3);
        v.record.set_x_pos(x);
        v.record.set_y_pos(y);
        v.record.set_z_pos(z);
        v.record.set_spritenum(spritenum);
        v.set_animation_state(animation_state);
        v
    }
    /// An effect of the given type at `sprite` and `progress`, whose test leaks it, with
    /// nothing observed yet.
    fn effect(r#type: EffectVehicleType, sprite: SpriteID, progress: u8) -> EffectVehicle {
        let v = EffectVehicle::of(VehicleRef::of(VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_EFFECT,
        )));
        v.record.set_subtype(r#type.to_underlying());
        v.set_sprite_seq(sprite);
        v.record.set_progress(progress);
        crate::vehicle::viewport::testing::place(v.record);
        observe(|o| *o = Observed::default());
        v
    }

    /// At the absorber's `ME(2)` entry, the catcher test reads the tile of (`x_pos`,
    /// `y_pos`) and starts its animation only when that tile is an industry with the catcher's
    /// graphics. (0x35, 0x52) is on tile (3, 5), index 323; its transpose (5, 3) is index 197.
    #[test]
    fn bubble_tick_animates_the_catcher_of_its_own_industry_tile() {
        crate::industrytype::clear_test_overrides();
        settings_client().sound.ambient.set(true);
        listen(None);
        for (industry, animated) in [(None, vec![]), (Some(197), vec![]), (Some(323), vec![323])] {
            let t = tables(industry);
            let animation = crate::animated_tile::Services {
                shared: t.shared,
                ..crate::test_tables::ANIMATION
            };
            let previous = crate::animated_tile::exchange(&raw const animation);
            let v = bubble(0x35, 0x52, 100, 6, 77);
            assert!(bubble_tick(v, &t));
            crate::animated_tile::exchange(previous);
            let state = |tile| {
                crate::map_func::World::new(t.shared)
                    .get_animated_tile_state(TileIndex::from_base(tile))
            };
            assert_eq!(
                state(323) == AnimatedTileState::Animated,
                !animated.is_empty()
            );
            assert_eq!(state(197), AnimatedTileState::Deleted);
            observe(|o| assert_eq!(o.dirty, animated));
            assert_eq!(heard(), [id(SoundFx::SND_31_BUBBLE_GENERATOR_SUCCESS)]);
            assert_eq!(v.record.first_sprite(), SPR_BUBBLE_0 + 0xA);
            assert_eq!(v.animation_state(), 79);
            assert_eq!(
                (v.record.x_pos(), v.record.y_pos(), v.record.z_pos()),
                (0x35, 0x52, 100)
            );
        }
    }

    /// With `ambient` off the bubble plays nothing at `ME(1)` and `ME(2)`, and `ME(1)`
    /// still draws its `Chance16I` number at `z_pos <= 180`.
    #[test]
    fn bubble_tick_without_ambient_sound_plays_nothing_and_still_draws() {
        settings_client().sound.ambient.set(false);
        listen(None);
        let t = tables(None);
        // `_bubble_float_sw[4]` is `ME(1)`; a zero draw bursts the bubble.
        GAME.set(0, 0);
        let v = bubble(10, 20, 180, 1, 3);
        assert!(bubble_tick(v, &t));
        assert_eq!(GAME.taken(), 1);
        assert_eq!(heard(), Vec::<u16>::new());
        assert_eq!(v.record.spritenum(), 5);
        // `_bubble_absorb[78]` is `ME(2)`.
        let v = bubble(10, 20, 100, 6, 77);
        assert!(bubble_tick(v, &t));
        assert_eq!(GAME.taken(), 0);
        assert_eq!(heard(), Vec::<u16>::new());
    }

    extern "C" fn unused_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        std::process::abort();
    }
    static ALLOCATED: std::sync::atomic::AtomicPtr<VehicleRecord> =
        std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
    extern "C" fn new_vehicle(kind: VehicleType) -> VehicleRef {
        assert_eq!(kind, VehicleType::VEH_EFFECT);
        VehicleRef::of(ALLOCATED.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Without room in the pool, creation returns `None` and calls nothing else: every
    /// other service of its tables aborts. Binds the process-wide creation table, so it
    /// runs in a child process.
    #[test]
    fn create_effect_vehicle_without_room_returns_none() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        let full = crate::test_kit::TestVehicles::new();
        full.leave_room(0);
        let creation: &'static CreationServices = Box::leak(Box::new(CreationServices {
            shared: Box::leak(Box::new(crate::services::Services {
                vehicle_pool: full.slot(),
                ..crate::test_tables::SHARED
            })),
            vehicles: &crate::test_tables::VEHICLE,
        }));
        openttd_rust_effect_bind(creation);
        assert!(create_effect_vehicle(1, 2, 3, EffectVehicleType::EV_ELECTRIC_SPARK).is_none());
    }

    /// Bind the process-wide creation table to `t`, with room in the pool.
    fn bind_creation(t: &Tables<'static>) {
        openttd_rust_effect_bind(Box::leak(Box::new(CreationServices {
            shared: t.shared,
            vehicles: Box::leak(Box::new(VehicleServices {
                new_vehicle,
                ..*t.vehicles
            })),
        })));
    }
    /// A fresh record, which the next creation returns and the test leaks.
    fn allocate_next() -> VehicleRef {
        let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_EFFECT);
        ALLOCATED.store(record, std::sync::atomic::Ordering::Relaxed);
        VehicleRef::of(record)
    }

    /// `SetAnimationState` and `SetAnimationSubstate` on a created effect write the state
    /// the new vehicle's record holds, which C++ reads in place. Binds the process-wide creation table,
    /// so it runs in a child process.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live record state")]
    fn created_effect_animation_setters_write_the_record_state() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        bind_creation(&tables(None));
        let record = allocate_next();
        let owner = record.effect();
        let v = create_effect_vehicle(1, 2, 3, EffectVehicleType::EV_ELECTRIC_SPARK).unwrap();
        assert_eq!(v.vehicle(), record);
        v.set_animation_state(0xBEEF);
        v.set_animation_substate(0xA5);
        // SAFETY: The owner the allocation returned, live for the rest of the test.
        let (animation_state, animation_substate) =
            unsafe { ((*owner).animation_state, (*owner).animation_substate) };
        assert_eq!((animation_state, animation_substate), (0xBEEF, 0xA5));
    }

    /// Each `_effect_init_procs` entry of `effectvehicle.cpp`: the first sprite and `progress`
    /// of the twelve types, the members an init leaves alone, and the position as given. Only
    /// the chimney smoke draws: bits 0 to 2 choose its sprite and bits 16 to 18 its progress.
    /// Binds the process-wide creation table, so it runs in a child process.
    #[test]
    fn create_effect_vehicle_initialises_each_type_as_the_original() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        bind_creation(&tables(None));
        let create = |r#type: u8| {
            let record = allocate_next();
            record.set_spritenum(99);
            let v = EffectVehicle::of(record);
            v.set_animation_state(u16::MAX);
            v.set_animation_substate(u8::MAX);
            observe(|o| *o = Observed::default());
            let created =
                create_effect_vehicle(13, -9, 21, EffectVehicleType::from_underlying(r#type));
            assert_eq!(created.unwrap().vehicle(), record);
            v
        };
        GAME.set(u32::MAX, u32::MAX);
        for (r#type, (sprite, progress)) in (0_u8..).zip([
            (3708, 7),
            (3079, 12),
            (3073, 0),
            (3084, 1),
            (2040, 12),
            (3709, 0),
            (3737, 0),
            (3725, 0),
            (1416, 0),
            (4751, 0),
            (2040, 12),
            (2040, 12),
        ]) {
            let v = create(r#type);
            assert_eq!(
                (v.first_sprite(), v.record.progress()),
                (sprite, progress),
                "type {type}"
            );
            assert_eq!(
                (v.record.x_pos(), v.record.y_pos(), v.record.z_pos()),
                (13, -9, 21)
            );
            assert_eq!(v.record.tile(), TileIndex::from_base(0));
            // Only the bulldozer sets its animation, and only the bubble its `spritenum`.
            let animation = if r#type == 8 {
                (0, 0)
            } else {
                (u16::MAX, u8::MAX)
            };
            assert_eq!((v.animation_state(), v.animation_substate()), animation);
            assert_eq!(v.spritenum(), if r#type == 9 { 0 } else { 99 });
            assert_eq!(GAME.taken(), u32::from(r#type == 0));
            observe(|o| assert_eq!(o.viewports, 1));
        }
        GAME.set(0x0005_0002, 0);
        let v = create(EffectVehicleType::EV_CHIMNEY_SMOKE.to_underlying());
        assert_eq!((v.first_sprite(), v.record.progress()), (3703, 5));
    }

    /// `CreateEffectVehicleRel` adds the offsets to the vehicle's position.
    /// `CreateEffectVehicleAbove` clamps only the coordinates of its terrain query: the effect
    /// keeps the ones it was given. Binds the process-wide creation table, so it runs in a child
    /// process.
    #[test]
    fn relative_effects_offset_the_vehicle_and_effects_above_clamp_only_the_terrain_query() {
        crate::services_assert::isolate_test!(isolate_test_check, unused_check);
        let position = |v: EffectVehicle| (v.record.x_pos(), v.record.y_pos(), v.record.z_pos());
        let mut map = TestMap::new(6, 6);
        // The tile the clamped query reads, the map's (0, 63), is the only raised one: its
        // north corner is one level up.
        map.set_height(TileIndex::from_base(63 * 64), 1);
        bind_creation(&tables_over_the_map());
        allocate_next();
        let v = create_effect_vehicle(40, 50, 60, EffectVehicleType::EV_CHIMNEY_SMOKE).unwrap();
        allocate_next();
        let relative =
            create_effect_vehicle_rel(v.vehicle(), -4, 5, -6, EffectVehicleType::EV_ELECTRIC_SPARK);
        assert_eq!(position(relative.unwrap()), (36, 55, 54));
        assert_eq!(position(v), (40, 50, 60));
        allocate_next();
        let above = create_effect_vehicle_above(-9, 2000, 17, EffectVehicleType::EV_ELECTRIC_SPARK);
        assert_eq!(position(above.unwrap()), (-9, 2000, 8 + 17));
    }

    /// `IncrementSprite` changes only the first sprite of the sequence, and the breakdown
    /// smoke's wrap replaces the sequence by the first one, keeping the palette of its slot.
    /// The smoke ends when its duration reaches zero, which a duration of zero passes.
    #[test]
    fn breakdown_smoke_steps_its_first_sprite_and_ends_with_its_duration() {
        use crate::gfx_type::PalSpriteID;
        let t = tables(None);
        let v = effect(EffectVehicleType::EV_BREAKDOWN_SMOKE, 3738, 7);
        v.set_animation_state(3);
        set_sequence(
            v,
            &[
                PalSpriteID {
                    sprite: 3738,
                    pal: 17,
                },
                PalSpriteID {
                    sprite: 3740,
                    pal: 19,
                },
            ],
        );
        assert!(v.tick(&t));
        assert_eq!(
            sequence(v),
            (
                2,
                PalSpriteID {
                    sprite: 3739,
                    pal: 17
                }
            )
        );
        v.set_first_sprite(3740);
        v.record.set_progress(15);
        assert!(v.tick(&t));
        assert_eq!(
            sequence(v),
            (
                1,
                PalSpriteID {
                    sprite: 3737,
                    pal: 0
                }
            )
        );

        for (duration, alive, left) in [(0, true, u16::MAX), (1, false, 0), (u16::MAX, true, 65534)]
        {
            let v = effect(EffectVehicleType::EV_BREAKDOWN_SMOKE, 3740, u8::MAX);
            v.set_animation_state(duration);
            assert_eq!(v.tick(&t), alive, "duration {duration}");
            assert_eq!((v.record.progress(), v.first_sprite()), (0, 3737));
            assert_eq!(v.animation_state(), left);
            observe(|o| assert_eq!(o.viewports, 1));
        }
    }
    /// Store `seq` in the effect's sprite sequence.
    #[expect(unsafe_code, reason = "stores to the test's own record")]
    fn set_sequence(v: EffectVehicle, seq: &[crate::gfx_type::PalSpriteID]) {
        // SAFETY: The test's live record; no reference to it lives here.
        unsafe {
            let mut sprites = (*v.record.0.as_ptr()).sprite_seq;
            sprites.seq[..seq.len()].copy_from_slice(seq);
            sprites.count = seq.len() as u32;
            (*v.record.0.as_ptr()).sprite_seq = sprites;
        }
    }
    /// The length of the effect's sprite sequence and its first sprite.
    #[expect(unsafe_code, reason = "reads the test's own record")]
    fn sequence(v: EffectVehicle) -> (u32, crate::gfx_type::PalSpriteID) {
        // SAFETY: The test's live record.
        let sprites = unsafe { (*v.record.0.as_ptr()).sprite_seq };
        (sprites.count, sprites.seq[0])
    }

    /// A large explosion ends at its last sprite, and only there: the increment wraps.
    #[test]
    fn large_explosion_ends_after_its_last_sprite() {
        let t = tables(None);
        for (sprite, next) in [(u32::MAX, Some(0)), (3723, Some(3724)), (3724, None)] {
            let v = effect(EffectVehicleType::EV_EXPLOSION_LARGE, sprite, 3);
            assert_eq!(
                v.tick(&t).then(|| v.first_sprite()),
                next,
                "sprite {sprite}"
            );
        }
    }

    /// At `ME(1)` of a floating bubble, `z_pos > 180` bursts it without a draw; otherwise it
    /// bursts with a chance of 1 in 96 over the low 16 bits of one draw. A burst plays the
    /// generator's failure; without one the bubble floats on. At `ME(0)` the bubble ends.
    #[test]
    fn floating_bubble_bursts_above_180_or_by_chance() {
        settings_client().sound.ambient.set(true);
        let t = tables(None);
        listen(None);
        let fail = id(SoundFx::SND_2F_BUBBLE_GENERATOR_FAIL);
        for (z, random, draws, burst) in [
            (180, 0, 1, true),
            (180, 682, 1, true),
            (180, 683, 1, false),
            (180, 65536, 1, true),
            (181, 683, 0, true),
        ] {
            GAME.set(random, 0);
            let v = bubble(10, 20, z, 1, 3);
            assert!(v.tick(&t));
            assert_eq!(GAME.taken(), draws, "z {z}, random {random}");
            assert_eq!(heard(), if burst { vec![fail] } else { vec![] });
            assert_eq!(
                v.spritenum(),
                if burst { 5 } else { 1 },
                "z {z}, random {random}"
            );
            assert_eq!((v.record.z_pos(), v.animation_state()), (z + 1, 0));
        }
        assert!(!bubble(0, 0, 0, 5, 3).tick(&t));
    }

    /// At `ME(2)` a bubble over the bubble catcher starts its animation, and over an industry
    /// tile of other graphics it does not. The tile's state is `Deleted`, so that starting it
    /// leaves the process-wide list as it is.
    #[test]
    fn absorbed_bubble_animates_only_the_bubble_catcher() {
        crate::industrytype::clear_test_overrides();
        let tile = TileIndex::from_base(64);
        let mut map = TestMap::new(6, 6);
        map.set_tile_type(tile, TileType::MP_INDUSTRY);
        let t = tables_over_the_map();
        let animation = Box::leak(Box::new(crate::animated_tile::Services {
            shared: t.shared,
            ..crate::test_tables::ANIMATION
        }));
        let previous = crate::animated_tile::exchange(animation);
        let state = |set: Option<AnimatedTileState>| {
            let world = crate::map_func::World::new(t.shared);
            if let Some(state) = set {
                world.set_animated_tile_state(tile, state);
            }
            world.get_animated_tile_state(tile)
        };
        for (gfx, animated) in [
            (
                IndustryGfx::GFX_BUBBLE_GENERATOR,
                AnimatedTileState::Deleted,
            ),
            (IndustryGfx::GFX_BUBBLE_CATCHER, AnimatedTileState::Animated),
        ] {
            crate::map_func::World::new(t.shared).set_industry_gfx(tile, gfx);
            state(Some(AnimatedTileState::Deleted));
            assert!(bubble(10, 20, 100, 6, 77).tick(&t));
            assert_eq!(state(None), animated, "graphics {}", gfx.base());
        }
        crate::animated_tile::exchange(previous);
    }

    /// `SteamSmokeTick`: starting from `progress = 255`, `z_pos` rises on every 8th progress
    /// value (`progress & 7 == 0`: ticks 1, 9, 17, ...) and the sprite advances on
    /// `progress & 0xF == 4` (ticks 5, 21, 37, 53) until `SPR_STEAM_SMOKE_4` ends the puff at
    /// tick 69 (`progress = 68`).
    #[test]
    fn steam_smoke_rises_every_eight_progress_values_until_deleted() {
        let t = tables(None);
        let v = effect(EffectVehicleType::EV_STEAM_SMOKE, SPR_STEAM_SMOKE_0, 255);
        v.record.set_z_pos(10);
        let mut expected_z = 10;
        let mut expected_sprite = SPR_STEAM_SMOKE_0;
        for step in 0_u8..69 {
            observe(|o| o.viewports = 0);
            let alive = v.tick(&t);
            assert_eq!(v.record.progress(), step, "step {step}");
            let mut moved = false;
            if (step & 7) == 0 {
                expected_z += 1;
                moved = true;
            }
            if (step & 0xF) == 4 {
                if expected_sprite == SPR_STEAM_SMOKE_4 {
                    assert!(!alive, "steam puff should end at progress {step}");
                    assert_eq!(v.record.z_pos(), expected_z);
                    observe(|o| assert_eq!(o.viewports, 0));
                    return;
                }
                expected_sprite += 1;
                moved = true;
            }
            assert!(alive, "steam puff ended early at progress {step}");
            assert_eq!(v.record.z_pos(), expected_z, "progress {step}");
            assert_eq!(v.first_sprite(), expected_sprite, "progress {step}");
            observe(|o| assert_eq!(o.viewports, u32::from(moved), "progress {step}"));
        }
        panic!("steam puff did not end after SPR_STEAM_SMOKE_4");
    }
}
