/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Process-wide animated-tile queue, dispatch and animation-trigger traversal. Scheduled
//! animation callbacks change only frames, sounds and deferred deletion; they cannot add or
//! erase queue entries. Specs and pool shells stay live across resolver calls, which cannot
//! reset specs or the map, yield, or destroy the animated shell.
#![allow(unsafe_code, missing_docs, clippy::cast_possible_truncation)]
use crate::animated_tile_map::AnimatedTileState;
use crate::base_station_base;
use crate::cargo_type::{INVALID_CARGO, NUM_CARGO};
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::game_state::GameState;
use crate::house::HouseSpec;
use crate::industry::{ShellHandle as IndustryShell, TileSpec as IndustrySpec};
use crate::newgrf_airport::AirportTileAnimationBase;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_callbacks::{
    CBID_AIRPTILE_ANIMATION_TRIGGER, CBID_INDTILE_ANIMATION_TRIGGER, CBID_OBJECT_ANIMATION_TRIGGER,
    CBID_STATION_ANIMATION_TRIGGER,
};
use crate::newgrf_roadstop::RoadStopAnimationBase;
use crate::newgrf_station::StationAnimationBase;
use crate::objects::ObjectAnimationBase;
use crate::station_cmd::{RailSpec, RoadSpec};
use crate::station_type::{
    AAT_ACCEPTANCE_TICK, AAT_BUILT, SAT_ACCEPTANCE_TICK, SAT_CARGO_TAKEN, SAT_NEW_CARGO,
};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town::resolver::HouseAnimationBase;
use crate::{
    industry::{ConstructionServices, Services as Industries, TileServices},
    objects::{Object, ObjectSpec},
    services::{Services as Shared, TownHandle},
    station::{BaseStation, Station},
    tile_type::{INVALID_TILE, MP_HOUSE, MP_INDUSTRY, MP_OBJECT, MP_STATION},
    town::Leaves,
};
use std::mem::MaybeUninit;
#[repr(C)]
pub struct AirportSpec {
    _private: [u8; 0],
}
/// The spec and object an `Animate*Tile` function reads for a tile; a null spec where the
/// tile has none.
#[repr(C)]
pub struct Entry<S, O> {
    pub spec: *const S,
    pub object: *mut O,
}
impl<S, O> Copy for Entry<S, O> {}
impl<S, O> Clone for Entry<S, O> {
    fn clone(&self) -> Self {
        *self
    }
}
/// The reads of one feature's `Animate*Tile`: its entry, and the `random_animation` argument
/// it passes to `AnimateTile`.
#[repr(C)]
pub struct Binding<S, O> {
    pub entry: extern "C" fn(u32) -> Entry<S, O>,
    pub random_animation: extern "C" fn(*const S) -> bool,
}
/// The reads of `AnimateAirportTile` that Rust does not hold: its `random_animation` argument.
#[repr(C)]
pub struct AirportBinding {
    pub random_animation: extern "C" fn(*const AirportSpec) -> bool,
}
#[repr(C)]
pub struct Services {
    pub shared: *const Shared,
    pub as_station: extern "C" fn(*mut BaseStation) -> *mut Station,
    pub is_station: extern "C" fn(*mut BaseStation) -> bool,
    pub roadstop_resolver: *const crate::newgrf_roadstop::Services,
    pub town: *const Leaves,
    pub industries: *const Industries,
    pub construction: *const ConstructionServices,
    pub industry_tiles: *const TileServices,
    pub house: *const Binding<HouseSpec, TownHandle>,
    pub industry: *const Binding<IndustrySpec, IndustryShell>,
    pub station: *const Binding<RailSpec, BaseStation>,
    pub airport: *const AirportBinding,
    pub airport_runtime: *const crate::newgrf_airport::Services,
    pub object: *const Binding<ObjectSpec, Object>,
    pub roadstop: *const Binding<RoadSpec, BaseStation>,
    pub state: extern "C" fn(u32) -> AnimatedTileState,
    pub set_state: extern "C" fn(u32, AnimatedTileState),
    pub house_spec: extern "C" fn(u16) -> *const HouseSpec,
    pub road_frame: extern "C" fn(*mut BaseStation, u32) -> u8,
    pub set_road_frame: extern "C" fn(*mut BaseStation, u32, u8) -> bool,
    pub rail_belongs: extern "C" fn(*mut BaseStation, u32) -> bool,
    pub station_triggers: extern "C" fn(*mut BaseStation, u8) -> bool,
    pub road_triggers: extern "C" fn(*mut BaseStation, u8) -> bool,
    pub rail_spec: extern "C" fn(u32) -> *const RailSpec,
    pub industry_object: extern "C" fn(u32) -> *mut IndustryShell,
    pub rail_spec_triggers: extern "C" fn(*const RailSpec) -> u16,
    pub road_spec_triggers: extern "C" fn(*const RoadSpec) -> u16,
    pub airport_spec_triggers: extern "C" fn(*const AirportSpec) -> u8,
    pub airport_area: extern "C" fn(*mut Station) -> TileArea,
    pub airport_belongs: extern "C" fn(*const Station, u32) -> bool,
    pub road_count: extern "C" fn(*mut BaseStation) -> usize,
    pub road_tile: extern "C" fn(*mut BaseStation, usize) -> u32,
}
static REGISTRY: GameState<*const Services> = GameState::new(std::ptr::null());
/// Install the immutable native table at `InitializeAnimatedTiles`, before play.
/// Native fixtures temporarily install a stack table and restore its predecessor.
/// No owner borrow spans installation; the previous table is never dereferenced.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_animation_exchange(
    table: *const Services,
) -> *const Services {
    REGISTRY.exchange(table)
}
pub(crate) fn services<'a>() -> &'a Services {
    // SAFETY: InitializeAnimatedTiles installs the process-lifetime native table
    // before any map use. A native test scope pins its replacement until restore.
    unsafe { REGISTRY.table() }
}

impl Services {
    pub fn shared(&self) -> &Shared {
        unsafe { &*self.shared }
    }
}
static QUEUE: GameState<Vec<u32>> = GameState::new(Vec::new());
fn queue<R>(f: impl FnOnce(&mut Vec<u32>) -> R) -> R {
    unsafe { f(&mut *QUEUE.get()) }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_count() -> usize {
    queue(|q| q.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_at(i: usize) -> u32 {
    queue(|q| q[i])
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_append(t: u32) {
    queue(|q| q.push(t));
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_initialize() {
    queue(Vec::clear);
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_add(tile: u32, dirty: bool) {
    add_animated_tile(crate::tile_type::TileIndex(tile), dirty);
}
/// `AddAnimatedTile`: add the given tile to the animated tile table (if it does not exist
/// yet). `mark_dirty` is whether to also mark the tile dirty.
pub(crate) fn add_animated_tile(tile: crate::tile_type::TileIndex, mark_dirty: bool) {
    let a = services();
    let s = a.shared();
    if mark_dirty {
        (s.mark_dirty)(tile.0);
    }
    let state = (a.state)(tile.0);

    /* Tile is already animated so nothing needs to happen. */
    if state == AnimatedTileState::ANIMATED {
        return;
    }

    /* Tile has no previous animation state, so add to the tile list. If the state is anything
     * other than None (e.g. Deleted) then the tile will still be in the list and does not need
     * to be added again. */
    if state == AnimatedTileState::NONE {
        queue(|q| q.push(tile.0));
    }

    (a.set_state)(tile.0, AnimatedTileState::ANIMATED);
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_delete(tile: u32, immediate: bool) {
    delete_animated_tile(TileIndex(tile), immediate);
}
/// `DeleteAnimatedTile`: stops animation on the given tile. `immediate` is whether to delete
/// the tile from the animated tile list immediately instead of waiting for the next tick.
pub(crate) fn delete_animated_tile(tile: TileIndex, immediate: bool) {
    let a = services();
    let tile = tile.0;
    if immediate {
        if (a.state)(tile) == AnimatedTileState::NONE {
            return;
        }

        /* The tile may be switched to a non-animatable tile soon, so we should remove it from the
         * animated tile list early. */
        (a.set_state)(tile, AnimatedTileState::NONE);

        /* To avoid having to move everything after this tile in the animated tile list, look for this tile
         * in the animated tile list and replace with last entry if not last. */
        queue(|q| {
            if let Some(i) = q.iter().position(|t| *t == tile) {
                q.swap_remove(i);
            }
        });

        return;
    }

    /* If the tile was animated, mark it for deletion from the tile list on the next animation loop. */
    if (a.state)(tile) == AnimatedTileState::ANIMATED {
        (a.set_state)(tile, AnimatedTileState::DELETED);
    }
}
/// `AnimateAnimatedTiles`: animate all tiles in the animated tile list, i.e. call
/// `AnimateTile` on them.
pub(crate) fn run() {
    let mut storage = MaybeUninit::uninit();
    // SAFETY: `AnimateAnimatedTiles` runs in the game loop, serialized by the game-state
    // mutex; the guard drops at the end of this body.
    let _landscape_framerate =
        unsafe { PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_LANDSCAPE) };

    let a = services();
    let mut i = 0;
    while i < openttd_rust_animation_count() {
        let tile = openttd_rust_animation_at(i);
        if (a.state)(tile) != AnimatedTileState::ANIMATED {
            (a.set_state)(tile, AnimatedTileState::NONE);
            queue(|q| {
                q.swap_remove(i);
            });
            continue;
        }
        animate_tile(crate::tile_type::TileIndex(tile));
        i += 1;
    }
}
pub(crate) fn may_animate(tile: u32, shared: &Shared) -> bool {
    matches!(
        (shared.tile_type)(tile),
        MP_HOUSE | MP_STATION | MP_INDUSTRY | MP_OBJECT
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_may_animate_abi(tile: u32) -> u8 {
    u8::from(may_animate(tile, services().shared()))
}
/// `AnimateTile`: call the animation proc of the tile's type.
pub(crate) fn animate_tile(tile: crate::tile_type::TileIndex) {
    let a = services();
    let s = a.shared();
    let index = tile.0;
    match (s.tile_type)(index) {
        MP_HOUSE => unsafe {
            crate::town::house::animate(a.town, a.shared, tile);
        },
        MP_INDUSTRY => unsafe {
            crate::industry::tile::animate_tile_industry(
                tile,
                &*a.industries,
                &*a.construction,
                &*a.industry_tiles,
            );
        },
        MP_OBJECT => openttd_rust_animate_object(index),
        MP_STATION => {
            if crate::map_func::World::new(s).station_has_rail(index) {
                openttd_rust_animate_station(index);
            } else if crate::station_map::is_airport(tile, s) {
                openttd_rust_animate_airport(index);
            } else if crate::map_func::World::new(s).any_road_stop_tile(index) {
                openttd_rust_animate_roadstop(index);
            }
        }
        _ => crate::movement::native_assert(s, false),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_afterload(clean: bool, flags: bool) {
    let a = services();
    if clean {
        let mut i = 0;
        while i < openttd_rust_animation_count() {
            let tile = openttd_rust_animation_at(i);
            let remove =
                openttd_rust_may_animate_abi(tile) == 0 || queue(|q| q[..i].contains(&tile));
            if remove {
                queue(|q| {
                    q.remove(i);
                });
            } else {
                i += 1;
            }
        }
    }
    if flags {
        for t in 0..(1_u32 << a.shared().map().log_x) * ((a.shared().map_max_y)() + 1) {
            if openttd_rust_may_animate_abi(t) != 0 {
                (a.set_state)(t, AnimatedTileState::NONE);
            }
        }
        for i in 0..openttd_rust_animation_count() {
            let t = openttd_rust_animation_at(i);
            if t != INVALID_TILE {
                (a.set_state)(t, AnimatedTileState::ANIMATED);
            }
        }
    }
}
/// One `Animate*Tile` function: its entry, which returns on a null spec, then `AnimateTile`
/// with the feature's `random_animation` argument and default extra data.
macro_rules! animate {
    ($fn:ident, $field:ident, $base:ty, $extra:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $fn(tile: u32) {
            let a = services();
            let b = unsafe { &*a.$field };
            let e = (b.entry)(tile);
            if e.spec.is_null() {
                return;
            }
            <$base>::animate_tile(
                e.spec,
                e.object,
                TileIndex(tile),
                (b.random_animation)(e.spec),
                $extra,
            );
        }
    };
}
animate!(
    openttd_rust_animate_house,
    house,
    HouseAnimationBase,
    crate::cargo_type::CargoTypes(0)
);
animate!(
    openttd_rust_animate_industry,
    industry,
    crate::industry::resolver::IndustryAnimationBase,
    0
);
animate!(
    openttd_rust_animate_station,
    station,
    StationAnimationBase,
    0
);
animate!(openttd_rust_animate_object, object, ObjectAnimationBase, 0);
animate!(
    openttd_rust_animate_roadstop,
    roadstop,
    RoadStopAnimationBase,
    0
);
/// `AnimateAirportTile`: the tile's spec, the null test, and only then its station.
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animate_airport(tile: u32) {
    let a = services();
    let runtime = unsafe { &*a.airport_runtime };
    let tile = TileIndex(tile);
    let ats = crate::newgrf_airport::airport_tile_spec_get_by_tile(tile, runtime);
    if ats.is_null() {
        return;
    }

    AirportTileAnimationBase::animate_tile(
        ats,
        crate::station_map::station_get_by_tile(tile, runtime),
        tile,
        (unsafe { &*a.airport }.random_animation)(ats),
        0,
    );
}
pub(crate) unsafe fn house_change(
    cb: u16,
    house: u16,
    obj: *mut TownHandle,
    tile: u32,
    random: u32,
    trigger: u32,
    extra: u64,
) {
    let a = services();
    HouseAnimationBase::change_animation_frame(
        crate::newgrf_callbacks::CallbackID(cb),
        (a.house_spec)(house),
        obj,
        TileIndex(tile),
        random,
        trigger,
        crate::cargo_type::CargoTypes(extra),
    );
}
pub(crate) unsafe fn industry_change(
    spec: *const std::ffi::c_void,
    tile: u32,
    random: u32,
    trigger: u32,
) {
    let a = services();
    let object = (a.industry_object)(tile);
    crate::industry::resolver::IndustryAnimationBase::change_animation_frame(
        CBID_INDTILE_ANIMATION_TRIGGER,
        spec.cast(),
        object,
        TileIndex(tile),
        random,
        trigger,
        0,
    );
}
pub(crate) unsafe fn object_change(
    spec: *const ObjectSpec,
    obj: *mut Object,
    tile: u32,
    random: u32,
    trigger: u32,
) {
    ObjectAnimationBase::change_animation_frame(
        CBID_OBJECT_ANIMATION_TRIGGER,
        spec,
        obj,
        TileIndex(tile),
        random,
        trigger,
        0,
    );
}
/// Kept out of line: the PBS comparison probe interposes this symbol
/// (`tools/simulation/rails.py`'s `pbs_interpose`), so a Rust caller such as
/// `animated_tile::rail_event` must call it, not an inlined copy of its shim.
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_station(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo: u8,
) {
    trigger_station_animation(
        st,
        crate::tile_type::TileIndex(tile),
        crate::station_type::StationAnimationTrigger(trigger),
        crate::cargo_type::CargoType(cargo),
    );
}
/// `TriggerStationAnimation`: trigger station animation of station `st` at `tile` for
/// `trigger`, limited to `cargo` unless it is `INVALID_CARGO`.
pub(crate) fn trigger_station_animation(
    st: *mut BaseStation,
    tile: crate::tile_type::TileIndex,
    trigger: crate::station_type::StationAnimationTrigger,
    cargo: crate::cargo_type::CargoType,
) {
    let (tile, trigger, cargo) = (tile.0, trigger.0, cargo.0);
    let a = services();
    if !(a.station_triggers)(st, trigger) {
        return;
    }
    let random = a.shared().random() as u16;
    /* List of coverage areas for each animation trigger */
    let areas = [
        crate::newgrf_station::TriggerArea::TA_TILE,
        crate::newgrf_station::TriggerArea::TA_WHOLE,
        crate::newgrf_station::TriggerArea::TA_WHOLE,
        crate::newgrf_station::TriggerArea::TA_PLATFORM,
        crate::newgrf_station::TriggerArea::TA_PLATFORM,
        crate::newgrf_station::TriggerArea::TA_PLATFORM,
        crate::newgrf_station::TriggerArea::TA_WHOLE,
        crate::newgrf_station::TriggerArea::TA_TILE,
        crate::newgrf_station::TriggerArea::TA_PLATFORM,
    ];
    let area = crate::newgrf_station::get_rail_tile_area(
        unsafe { &*a.shared },
        st,
        crate::tile_type::TileIndex(tile),
        areas[usize::from(trigger)],
    );
    area.tiles_raw(a.shared().map()).for_each(|t| {
        if !(a.rail_belongs)(st, t) {
            return;
        }
        let spec = (a.rail_spec)(t);
        if !spec.is_null() && (a.rail_spec_triggers)(spec) & (1 << trigger) != 0 {
            let extra = if cargo < NUM_CARGO {
                {
                    // SAFETY: a spec with Action 3 sprites has its live file.
                    let grffile = unsafe {
                        crate::newgrf::GRFFileRef::of(
                            a.shared(),
                            (a.shared().specs().station().grffile)(spec).cast(),
                        )
                    };
                    (u16::from(grffile.cargo_map(crate::cargo_type::CargoType(cargo))) << 8) as u8
                }
            } else {
                0
            };
            StationAnimationBase::change_animation_frame(
                CBID_STATION_ANIMATION_TRIGGER,
                spec,
                st,
                TileIndex(t),
                (u32::from(random) << 16) | (a.shared().random() & 0xFFFF),
                u32::from(trigger) | u32::from(extra),
                0,
            );
        }
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_roadstop(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo: u8,
) {
    let a = services();
    if !(a.road_triggers)(st, trigger) {
        return;
    }
    let random = a.shared().random() as u16;
    let process = |t| {
        let spec =
            unsafe { crate::newgrf_roadstop::openttd_rust_roadstop_spec(t, a.roadstop_resolver) };
        if !spec.is_null() && (a.road_spec_triggers)(spec) & (1 << trigger) != 0 {
            let extra = if cargo < NUM_CARGO {
                {
                    // SAFETY: a spec with Action 3 sprites has its live file.
                    let grffile = unsafe {
                        crate::newgrf::GRFFileRef::of(
                            a.shared(),
                            (a.shared().specs().road_stop().grffile)(spec).cast(),
                        )
                    };
                    (u16::from(grffile.cargo_map(crate::cargo_type::CargoType(cargo))) << 8) as u8
                }
            } else {
                0
            };
            RoadStopAnimationBase::change_animation_frame(
                CBID_STATION_ANIMATION_TRIGGER,
                spec,
                st,
                TileIndex(t),
                (u32::from(random) << 16) | (a.shared().random() & 0xFFFF),
                u32::from(trigger) | u32::from(extra),
                0,
            );
        }
    };
    if matches!(
        trigger,
        SAT_NEW_CARGO | SAT_CARGO_TAKEN | SAT_ACCEPTANCE_TICK
    ) {
        for i in 0..(a.road_count)(st) {
            process((a.road_tile)(st, i));
        }
    } else {
        process(tile);
    }
}
fn airport_trigger(
    a: &Services,
    st: *mut Station,
    tile: u32,
    trigger: u8,
    random: u32,
    extra: u8,
) -> bool {
    let spec = crate::newgrf_airport::airport_tile_spec_get_by_tile(
        crate::tile_type::TileIndex(tile),
        unsafe { &*a.airport_runtime },
    );
    if (a.airport_spec_triggers)(spec) & (1 << trigger) == 0 {
        return false;
    }
    AirportTileAnimationBase::change_animation_frame(
        CBID_AIRPTILE_ANIMATION_TRIGGER,
        spec,
        st,
        TileIndex(tile),
        random,
        u32::from(trigger) | u32::from(extra),
        0,
    );
    true
}
/// `TriggerAirportTileAnimation`: trigger the animation of an airport tile, drawing its
/// random bits first.
pub(crate) fn trigger_airport_tile_animation(
    st: *mut Station,
    tile: crate::tile_type::TileIndex,
    trigger: crate::station_type::AirportAnimationTrigger,
) -> bool {
    let a = services();
    airport_trigger(a, st, tile.0, trigger.0, a.shared().random(), 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_airport_tile_abi(
    st: *mut Station,
    tile: u32,
    trigger: u8,
) -> u8 {
    u8::from(trigger_airport_tile_animation(
        st,
        crate::tile_type::TileIndex(tile),
        crate::station_type::AirportAnimationTrigger(trigger),
    ))
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_trigger_airport_abi(st: *mut Station, trigger: u8, cargo: u8) -> u8 {
    let a = services();
    let area = (a.airport_area)(st);
    if area.tile.0 == INVALID_TILE {
        return u8::from(false);
    }
    let mut ret = true;
    let mut random = a.shared().random();
    area.tiles_raw(a.shared().map()).for_each(|t| {
        if !(a.airport_belongs)(st, t) {
            return;
        }
        let spec = crate::newgrf_airport::airport_tile_spec_get_by_tile(
            crate::tile_type::TileIndex(t),
            unsafe { &*a.airport_runtime },
        );
        if !(a.shared().specs().airport_tile().has_grf_file)(spec) {
            return;
        }
        let extra = if cargo < NUM_CARGO {
            {
                // SAFETY: a spec with Action 3 sprites has its live file.
                let grffile = unsafe {
                    crate::newgrf::GRFFileRef::of(
                        a.shared(),
                        (a.shared().specs().airport_tile().grffile)(spec).cast(),
                    )
                };
                (u16::from(grffile.cargo_map(crate::cargo_type::CargoType(cargo))) << 8) as u8
            }
        } else {
            0
        };
        if airport_trigger(a, st, t, trigger, random, extra) {
            crate::bitmath_func::sb(&mut random, 0, 16, a.shared().random());
        } else {
            ret = false;
        }
    });
    u8::from(ret)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAnimationServices" ["probe"] => Services {
        shared,
        as_station,
        is_station,
        roadstop_resolver,
        town,
        industries,
        construction,
        industry_tiles,
        house,
        industry,
        station,
        airport,
        airport_runtime,
        object,
        roadstop,
        state,
        set_state,
        house_spec,
        road_frame,
        set_road_frame,
        rail_belongs,
        station_triggers,
        road_triggers,
        rail_spec, industry_object,
        rail_spec_triggers,
        road_spec_triggers,
        airport_spec_triggers,
        airport_area,
        airport_belongs,
        road_count,
        road_tile,
    };
    "OpenTTDAnimationArea" ["probe"] => TileArea { tile, w => width, h => height };
    "OpenTTDHouseAnimation" ["probe"] => Binding<HouseSpec, TownHandle> { entry, random_animation };
    "OpenTTDIndustryAnimation" ["probe"] => Binding<IndustrySpec, IndustryShell> { entry, random_animation };
    "OpenTTDStationAnimation" ["probe"] => Binding<RailSpec, BaseStation> { entry, random_animation };
    "OpenTTDAirportAnimation" ["probe"] => AirportBinding { random_animation };
    "OpenTTDObjectAnimation" ["probe"] => Binding<ObjectSpec, Object> { entry, random_animation };
    "OpenTTDRoadStopAnimation" ["probe"] => Binding<RoadSpec, BaseStation> { entry, random_animation };
    "OpenTTDHouseAnimationEntry" ["probe"] => Entry<HouseSpec, TownHandle> { spec, object };
    "OpenTTDIndustryAnimationEntry" ["probe"] => Entry<IndustrySpec, IndustryShell> { spec, object };
    "OpenTTDStationAnimationEntry" ["probe"] => Entry<RailSpec, BaseStation> { spec, object };
    "OpenTTDObjectAnimationEntry" ["probe"] => Entry<ObjectSpec, Object> { spec, object };
    "OpenTTDRoadStopAnimationEntry" ["probe"] => Entry<RoadSpec, BaseStation> { spec, object };
}

pub(crate) fn rail_event(st: *mut BaseStation, tile: u32, trigger: u8, random_trigger: u8) {
    crate::newgrf_station::openttd_rust_station_randomisation(
        st,
        tile,
        random_trigger,
        INVALID_CARGO,
    );
    openttd_rust_trigger_station(st, tile, trigger, INVALID_CARGO);
}
pub(crate) fn road_event(st: *mut BaseStation, tile: u32, trigger: u8, random_trigger: u8) {
    unsafe {
        crate::newgrf_roadstop::openttd_rust_roadstop_randomise(
            st,
            tile,
            random_trigger,
            INVALID_CARGO,
            services().roadstop_resolver,
        );
    }
    openttd_rust_trigger_roadstop(st, tile, trigger, INVALID_CARGO);
}
pub(crate) fn cargo_event(
    st: *mut BaseStation,
    cargo: u8,
    trigger: u8,
    airport_trigger: u8,
    random_trigger: u8,
) {
    let a = services();
    let tile = base_station_base::xy(st);
    crate::newgrf_station::openttd_rust_station_randomisation(st, tile.0, random_trigger, cargo);
    openttd_rust_trigger_station(st, tile.0, trigger, cargo);
    openttd_rust_trigger_airport_abi((a.as_station)(st), airport_trigger, cargo);
    unsafe {
        crate::newgrf_roadstop::openttd_rust_roadstop_randomise(
            st,
            tile.0,
            random_trigger,
            cargo,
            a.roadstop_resolver,
        );
    }
    openttd_rust_trigger_roadstop(st, tile.0, trigger, cargo);
}
pub(crate) fn acceptance(st: *mut BaseStation) {
    let a = services();
    let tile = base_station_base::xy(st);
    openttd_rust_trigger_station(st, tile.0, SAT_ACCEPTANCE_TICK, INVALID_CARGO);
    openttd_rust_trigger_roadstop(st, tile.0, SAT_ACCEPTANCE_TICK, INVALID_CARGO);
    if (a.is_station)(st) {
        openttd_rust_trigger_airport_abi((a.as_station)(st), AAT_ACCEPTANCE_TICK, INVALID_CARGO);
    }
}
pub(crate) fn airport_built(st: *mut BaseStation, tile: u32) {
    openttd_rust_trigger_airport_tile_abi((services().as_station)(st), tile, AAT_BUILT);
}

/// Borrow the immutable road-stop leaf table installed before animation/gameplay.
pub(crate) fn roadstop_resolver_services() -> *const crate::newgrf_roadstop::Services {
    services().roadstop_resolver
}
