/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Road-stop invocation and spec-association policy. Shells and vectors stay native; element
//! observations end before resize or Action2 evaluation. Resolver invocations cannot reset
//! the map or yield the game-state mutex.
// Casts preserve the native uint8/uint16 assignments and accessor narrowing.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
use crate::cargo_type::{CargoType, NUM_CARGO};
use crate::game_state::GameState;
use crate::newgrf_callbacks::{CallbackID, RoadStopCallbackMask, RoadStopCallbackMasks};
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_specs::{SpecServices, Specs};
use crate::newgrf_spritegroup::RegisterSpan;
use crate::road_type::RoadType;
use crate::station_type::StationType;
use crate::station_type::{
    ROAD_WAYPOINT, SRT_CARGO_TAKEN, SRT_NEW_CARGO, STATION_BUS, STATION_TRUCK,
};
use crate::table::strings::{STR_STATION_CLASS_DFLT, STR_STATION_CLASS_WAYP};
use crate::tile_type::INVALID_TILE;
use crate::tile_type::TileIndex;
use crate::{
    services::{Services as Shared, TownHandle},
    station::BaseStation,
    station_cmd::RoadSpec,
};
use std::{ffi::c_void, ptr};
#[repr(C)]
#[derive(Clone, Copy)]
pub struct State {
    pub station: *mut BaseStation,
    pub spec: *const RoadSpec,
    pub root: *const c_void,
    pub town_scope: *mut c_void,
    pub tile: u32,
    pub roadtype: u8,
    pub kind: u8,
    pub view: u8,
    pub cargo: u8,
}
#[repr(C)]
pub struct SpecKey {
    pub grfid: u32,
    pub local_id: u16,
}
#[repr(C)]
pub struct SpecVacancy {
    pub spec: *const RoadSpec,
    pub grfid: u32,
}
#[repr(C)]
pub struct SpecTriggers {
    pub animation: u16,
    pub cargo: u64,
}
#[repr(C)]
pub struct Reseed {
    pub reseed: u32,
    pub used: u8,
}
#[repr(C)]
pub struct Services {
    pub rebind: unsafe extern "C" fn(*mut BaseStation, usize, *const RoadSpec),
    pub base_scope: unsafe extern "C" fn(*mut c_void, u8, u8) -> *mut c_void,
    pub build_date: unsafe extern "C" fn(*const BaseStation) -> i32,
    pub by_tile: unsafe extern "C" fn(u32) -> *mut BaseStation,
    pub cached_cargo: unsafe extern "C" fn(*const BaseStation) -> u64,
    pub clear: unsafe extern "C" fn(*mut BaseStation) -> (),
    pub company: unsafe extern "C" fn(u8, *const c_void) -> u32,
    pub custom: unsafe extern "C" fn(u32) -> bool,
    pub facilities: unsafe extern "C" fn(*const BaseStation) -> u8,
    pub frame: unsafe extern "C" fn(*mut BaseStation, u32) -> u8,
    pub group: unsafe extern "C" fn(*const RoadSpec, u8) -> *const c_void,
    pub group_cargo: unsafe extern "C" fn(*const RoadSpec, usize) -> u8,
    pub group_count: unsafe extern "C" fn(*const RoadSpec) -> usize,
    pub index: unsafe extern "C" fn(u32) -> u32,
    pub is_station: unsafe extern "C" fn(*mut BaseStation) -> bool,
    pub make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
    pub owner: unsafe extern "C" fn(*mut BaseStation) -> u8,
    pub random_bits: unsafe extern "C" fn(*const BaseStation) -> u16,
    pub resize: unsafe extern "C" fn(*mut BaseStation, usize) -> (),
    pub resolve_callback: unsafe extern "C" fn(*const State, u16, u32, u32, *mut i32, usize) -> u16,
    pub resolve_reseed: unsafe extern "C" fn(*const State, u8) -> Reseed,
    pub set_cached: unsafe extern "C" fn(*mut BaseStation, u16, u64) -> (),
    pub set_random_bits: unsafe extern "C" fn(*mut BaseStation, u16) -> (),
    pub set_slot: unsafe extern "C" fn(*mut BaseStation, u8, *const RoadSpec, u32, u16) -> (),
    pub set_tile_random: unsafe extern "C" fn(*mut BaseStation, u32, u8) -> (),
    pub set_waiting: unsafe extern "C" fn(*mut BaseStation, u8) -> (),
    pub shared: *const Shared,
    pub slot_grfid: unsafe extern "C" fn(*const BaseStation, usize) -> u32,
    pub slot_key: unsafe extern "C" fn(*const BaseStation, usize) -> SpecKey,
    pub slot_spec: unsafe extern "C" fn(*const BaseStation, usize) -> *const RoadSpec,
    pub slot_vacancy: unsafe extern "C" fn(*const BaseStation, usize) -> SpecVacancy,
    pub spec_cargo: unsafe extern "C" fn(*const RoadSpec) -> u64,
    pub spec_count: unsafe extern "C" fn(*const BaseStation) -> usize,
    pub spec_triggers: unsafe extern "C" fn(*const RoadSpec) -> SpecTriggers,
    pub station_id: unsafe extern "C" fn(*mut BaseStation) -> u16,
    pub tile: unsafe extern "C" fn(*mut BaseStation, usize) -> u32,
    pub tile_count: unsafe extern "C" fn(*mut BaseStation) -> usize,
    pub tile_random: unsafe extern "C" fn(*const BaseStation, u32) -> u8,
    pub town: unsafe extern "C" fn(*const BaseStation) -> *mut TownHandle,
    pub town_tile: unsafe extern "C" fn(*const TownHandle) -> u32,
    pub waiting: unsafe extern "C" fn(*const BaseStation) -> u8,
}
impl Services {
    fn shared(&self) -> &Shared {
        unsafe { &*self.shared }
    }
    fn map(&self) -> crate::map_func::Map {
        self.shared().map()
    }
    fn random(&self) -> u32 {
        (self.shared().random)(self.shared().context)
    }
}
unsafe fn init(c: *mut State, s: &Services) {
    let st = unsafe { (*c).station };
    let spec = unsafe { (*c).spec };
    let mut cargo = crate::newgrf_commons::SG_DEFAULT_NA;
    if st.is_null() {
        cargo = crate::newgrf_commons::SG_PURCHASE;
    } else if unsafe { (s.is_station)(st) } {
        for i in 0..unsafe { (s.group_count)(spec) } {
            let candidate = unsafe { (s.group_cargo)(spec, i) };
            if candidate < NUM_CARGO
                && crate::newgrf_station::cargo_count(st, CargoType(candidate)) > 0
            {
                cargo = candidate;
                break;
            }
        }
    }
    let mut root = unsafe { (s.group)(spec, cargo) };
    if root.is_null() {
        cargo = crate::newgrf_commons::SG_DEFAULT;
        root = unsafe { (s.group)(spec, cargo) };
    }
    unsafe {
        (*c).cargo = cargo;
        (*c).root = root;
    }
}
fn state(
    spec: *const RoadSpec,
    station: *mut BaseStation,
    tile: u32,
    roadtype: u8,
    kind: u8,
    view: u8,
    s: &Services,
) -> State {
    let mut c = State {
        station,
        spec,
        root: ptr::null(),
        town_scope: ptr::null_mut(),
        tile,
        roadtype,
        kind,
        view,
        cargo: 0,
    };
    unsafe {
        init(&raw mut c, s);
    }
    c
}
unsafe fn town(c: State, s: &Services) -> *mut TownHandle {
    if c.station.is_null() {
        crate::town::spatial::closest(s.shared(), c.tile, u32::MAX).cast_mut()
    } else {
        unsafe { (s.town)(c.station) }
    }
}
unsafe fn town_scope(c: *mut State, ro: *mut c_void, s: &Services) -> *mut c_void {
    let current = unsafe { *c };
    if current.town_scope.is_null() {
        let t = unsafe { town(current, s) };
        if t.is_null() {
            return ptr::null_mut();
        }
        let scope = unsafe { (s.make_town)(ro, t, current.station.is_null()) };
        unsafe {
            (*c).town_scope = scope;
        }
    }
    unsafe { (*c).town_scope }
}
pub(crate) unsafe fn variable(
    c: State,
    ro: *mut c_void,
    file: *const c_void,
    variable: u8,
    parameter: u32,
    available: *mut bool,
    s: &Services,
) -> u32 {
    let shared = s.shared();
    match variable {
        0x40 => return u32::from(c.view),
        0x41 => {
            return if c.kind == STATION_BUS {
                0
            } else if c.kind == STATION_TRUCK {
                1
            } else {
                2
            };
        }
        0x42 => {
            return if c.tile == INVALID_TILE {
                0
            } else {
                (u32::from(
                    crate::map_func::World::new(shared)
                        .tile_slope(TileIndex(c.tile))
                        .0,
                ) << 8)
                    | (shared.terrain_type)(c.tile)
            };
        }
        0x43 | 0x44 => {
            let tram = variable == 0x44;
            let rt = if c.tile == INVALID_TILE {
                if crate::road::get_road_tram_type_raw(c.roadtype).0 == tram {
                    c.roadtype
                } else {
                    crate::road_type::INVALID_ROADTYPE
                }
            } else {
                if tram {
                    (shared.tram_type)(c.tile).0
                } else {
                    (shared.road_type)(c.tile)
                }
            };
            return if rt == crate::road_type::INVALID_ROADTYPE {
                u32::MAX
            } else {
                u32::from(crate::type_registry::openttd_rust_road_reverse(
                    rt,
                    (s.shared().specs().road_stop().grffile)(c.spec).cast(),
                ))
            };
        }
        0x45 | 0x46 => {
            let edge = if variable == 0x45 {
                u32::from(crate::house::HOUSE_ZONE_TOWN_EDGE) << 16
            } else {
                0
            };
            if c.tile == INVALID_TILE {
                return edge;
            }
            let t = unsafe { town(c, s) };
            if t.is_null() {
                return edge;
            }
            let xy = unsafe { (s.town_tile)(t) };
            return if variable == 0x45 {
                (u32::from(unsafe { crate::town::radius_from_shell(s.shared(), t, c.tile) }) << 16)
                    | s.map()
                        .distance_manhattan(TileIndex(c.tile), TileIndex(xy))
                        .min(65535)
            } else {
                s.map().distance_square(TileIndex(c.tile), TileIndex(xy))
            };
        }
        0x47 => {
            return unsafe {
                (s.company)(
                    if c.station.is_null() {
                        (shared.current_company)()
                    } else {
                        (s.owner)(c.station)
                    },
                    ptr::null(),
                )
            };
        }
        0x49 => {
            return if c.tile == INVALID_TILE {
                0
            } else {
                u32::from(unsafe { (s.frame)(c.station, c.tile) })
            };
        }
        0x50 => return if c.tile == INVALID_TILE { 1 << 4 } else { 0 },
        0x66 => {
            if c.tile == INVALID_TILE {
                return u32::MAX;
            }
            let tile = if parameter == 0 {
                c.tile
            } else {
                (shared.nearby_tile)(parameter as u8, c.tile)
            };
            return if crate::map_func::World::new(shared).any_road_stop_tile(tile)
                && (shared.station_index)(tile) == unsafe { (s.station_id)(c.station) }
            {
                u32::from(unsafe { (s.frame)(c.station, tile) })
            } else {
                u32::MAX
            };
        }
        0x67 => {
            if c.tile == INVALID_TILE {
                return 0;
            }
            let tile = if parameter == 0 {
                c.tile
            } else {
                (shared.nearby_tile)(parameter as u8, c.tile)
            };
            return (shared.nearby_tile_information)(
                tile,
                (s.shared().resolver_grf_version)(ro) >= 8,
            );
        }
        0x68 | 0x6a | 0x6b => {
            if c.tile == INVALID_TILE {
                return u32::MAX;
            }
            let tile = (shared.nearby_tile)(parameter as u8, c.tile);
            if !crate::map_func::World::new(shared).any_road_stop_tile(tile) {
                return u32::MAX;
            }
            if variable == 0x6a {
                return if unsafe { (s.custom)(tile) } {
                    unsafe { (s.slot_grfid)((s.by_tile)(tile), (s.index)(tile) as usize) }
                } else {
                    0
                };
            }
            if variable == 0x6b && !unsafe { (s.custom)(tile) } {
                return 0xfffe;
            }
            let grfid = unsafe { (s.slot_grfid)(c.station, (s.index)(c.tile) as usize) };
            if variable == 0x6b {
                let slot = unsafe { (s.slot_key)((s.by_tile)(tile), (s.index)(tile) as usize) };
                return if slot.grfid == grfid {
                    u32::from(slot.local_id)
                } else {
                    0xfffe
                };
            }
            let mut res = (u32::from((shared.station_gfx)(tile)) << 12)
                | (u32::from((shared.station_gfx)(c.tile) != (shared.station_gfx)(tile)) << 11)
                | (u32::from((shared.station_index)(tile) == unsafe { (s.station_id)(c.station) })
                    << 10);
            let kind = (shared.station_type)(tile).0;
            if kind == STATION_TRUCK {
                res |= 1 << 16;
            }
            if kind == ROAD_WAYPOINT {
                res |= 2 << 16;
            }
            if kind == c.kind {
                res |= 1 << 20;
            }
            if unsafe { (s.custom)(tile) } {
                let slot = unsafe { (s.slot_key)((s.by_tile)(tile), (s.index)(tile) as usize) };
                res |= (1 << if slot.grfid == grfid { 8 } else { 9 })
                    | u32::from(slot.local_id.min(255));
            }
            return res;
        }
        0x7a => {
            return (s.shared().specs().road_stop().badges)(c.spec).get_badge_variable_result_raw(
                s.shared(),
                ro,
                parameter,
            );
        }
        0xf0 => {
            return if c.station.is_null() {
                0
            } else {
                u32::from(unsafe { (s.facilities)(c.station) })
            };
        }
        0xfa => {
            let date = if c.station.is_null() {
                crate::timer_game_common::calendar_date().0
            } else {
                unsafe { (s.build_date)(c.station) }
            };
            return date
                .wrapping_sub(crate::timer_game_common::DAYS_TILL_ORIGINAL_BASE_YEAR)
                .clamp(0, 65535) as u32;
        }
        _ => {}
    }
    if !c.station.is_null() {
        return unsafe {
            crate::newgrf_station::base_station_get_newgrf_variable_raw(
                c.station,
                file,
                variable,
                parameter as u8,
                available,
            )
        };
    }
    unsafe {
        *available = false;
    }
    u32::MAX
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_init(c: *mut State, s: *const Services) {
    unsafe {
        init(c, &*s);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_variable(
    c: *const State,
    ro: *mut c_void,
    file: *const c_void,
    var: u8,
    param: u32,
    available: *mut bool,
    s: *const Services,
) -> u32 {
    unsafe { variable(*c, ro, file, var, param, available, &*s) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_random(
    c: *const State,
    triggers: bool,
    s: *const Services,
) -> u32 {
    unsafe { scope_random(c, triggers, s) }
}
/// `RoadStopScopeResolver::GetRandomBits`, or `GetRandomTriggers` for `triggers`.
///
/// # Safety
/// The evaluating C++ object's live state, under the serialized resolver contract.
pub(crate) unsafe fn scope_random(c: *const State, triggers: bool, s: *const Services) -> u32 {
    let c = unsafe { *c };
    let s = unsafe { &*s };
    if c.station.is_null() {
        return 0;
    }
    if triggers {
        return u32::from(unsafe { (s.waiting)(c.station) });
    }
    let mut bits = u32::from(unsafe { (s.random_bits)(c.station) });
    if c.tile != INVALID_TILE && unsafe { (s.is_station)(c.station) } {
        bits |= u32::from(unsafe { (s.tile_random)(c.station, c.tile) }) << 16;
    }
    bits
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_town(
    c: *mut State,
    ro: *mut c_void,
    s: *const Services,
) -> *mut c_void {
    unsafe { town_scope(c, ro, &*s) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_scope(
    c: *mut State,
    ro: *mut c_void,
    own: *mut c_void,
    scope: u8,
    relative: u8,
    s: *const Services,
) -> *mut c_void {
    unsafe {
        get_scope(
            c,
            ro,
            own,
            crate::newgrf_spritegroup::VarSpriteGroupScope(scope),
            relative,
            s,
        )
    }
}
/// `RoadStopResolverObject::GetScope`.
///
/// # Safety
/// The evaluating C++ object's live state, under the serialized resolver contract.
pub(crate) unsafe fn get_scope(
    c: *mut State,
    ro: *mut c_void,
    own: *mut c_void,
    scope: crate::newgrf_spritegroup::VarSpriteGroupScope,
    relative: u8,
    s: *const Services,
) -> *mut c_void {
    if scope == crate::newgrf_spritegroup::VarSpriteGroupScope::VSG_SCOPE_SELF {
        return own;
    }
    let s = unsafe { &*s };
    if scope == crate::newgrf_spritegroup::VarSpriteGroupScope::VSG_SCOPE_PARENT {
        let town = unsafe { town_scope(c, ro, s) };
        if !town.is_null() {
            return town;
        }
    }
    unsafe { (s.base_scope)(ro, scope.0, relative) }
}
/// The parameters of `GetRoadStopCallback` but its registers, under their names and in their
/// order.
pub(crate) struct RoadStopCallbackArgs {
    pub(crate) callback: CallbackID,
    pub(crate) param1: u32,
    pub(crate) param2: u32,
    pub(crate) roadstopspec: *const RoadSpec,
    pub(crate) st: *mut BaseStation,
    pub(crate) tile: TileIndex,
    pub(crate) roadtype: RoadType,
    pub(crate) r#type: StationType,
    pub(crate) view: u8,
}
/// `GetRoadStopCallback`: the road stop callback `args`, whose registers from 100 go to
/// `regs100`. `s` is the road-stop resolver table, which each caller passes.
pub(crate) fn get_road_stop_callback(
    args: &RoadStopCallbackArgs,
    regs100: RegisterSpan,
    s: &Services,
) -> u16 {
    let c = state(
        args.roadstopspec,
        args.st,
        args.tile.0,
        args.roadtype.0,
        args.r#type.0,
        args.view,
        s,
    );
    unsafe {
        (s.resolve_callback)(
            &raw const c,
            args.callback.0,
            args.param1,
            args.param2,
            regs100.data(),
            regs100.size(),
        )
    }
}
/// [`get_road_stop_callback`], for the C++ facade.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_callback(
    cb: u16,
    p1: u32,
    p2: u32,
    spec: *const RoadSpec,
    st: *mut BaseStation,
    tile: u32,
    roadtype: u8,
    kind: u8,
    view: u8,
    regs: *mut i32,
    size: usize,
    s: *const Services,
) -> u16 {
    get_road_stop_callback(
        &RoadStopCallbackArgs {
            callback: CallbackID(cb),
            param1: p1,
            param2: p2,
            roadstopspec: spec,
            st,
            tile: TileIndex(tile),
            roadtype: RoadType(roadtype),
            r#type: StationType(kind),
            view,
        },
        RegisterSpan::from_raw(regs, size),
        unsafe { &*s },
    )
}
unsafe fn spec_entry(
    tile: u32,
    s: &Services,
) -> crate::animated_tile::Entry<RoadSpec, BaseStation> {
    let mut entry = crate::animated_tile::Entry {
        spec: ptr::null(),
        object: ptr::null_mut(),
    };
    if !unsafe { (s.custom)(tile) } {
        return entry;
    }
    let st = unsafe { (s.by_tile)(tile) };
    let index = unsafe { (s.index)(tile) } as usize;
    if index < unsafe { (s.spec_count)(st) } {
        entry.spec = unsafe { (s.slot_spec)(st, index) };
        if !entry.spec.is_null() {
            entry.object = st;
        }
    }
    entry
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_spec(
    tile: u32,
    s: *const Services,
) -> *const RoadSpec {
    unsafe { spec_entry(tile, &*s).spec }
}
/// Direct animation binding: the registry is installed before synchronous play;
/// native spec/pool handles remain live until this entry returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_animation_entry(
    tile: u32,
    out: *mut crate::animated_tile::Entry<RoadSpec, BaseStation>,
) {
    // SAFETY: the synchronous native adapter supplies aligned stack output that
    // remains valid until this call returns; spec_entry initializes both handles.
    unsafe {
        out.write(spec_entry(
            tile,
            &*crate::animated_tile::roadstop_resolver_services(),
        ));
    }
}
/// `GetAnimRoadStopCallback`: wrapper for animation control, see `GetRoadStopCallback`.
fn get_anim_road_stop_callback(
    callback: CallbackID,
    param1: u32,
    param2: u32,
    roadstopspec: *const RoadSpec,
    st: *mut BaseStation,
    tile: TileIndex,
    _: i32,
) -> u16 {
    let s = unsafe { &*crate::animated_tile::roadstop_resolver_services() };
    let world = crate::map_func::World::new(s.shared());
    get_road_stop_callback(
        &RoadStopCallbackArgs {
            callback,
            param1,
            param2,
            roadstopspec,
            st,
            tile,
            roadtype: RoadType::INVALID_ROADTYPE,
            r#type: world.asserted(|m| crate::station_map::get_station_type(m, tile)),
            view: world.get_station_gfx(tile).0,
        },
        RegisterSpan::EMPTY,
        s,
    )
}
/// `RoadStopAnimationFrameAnimationHelper`: the frame is the road stop's in its station.
pub(crate) struct RoadStopAnimationFrameAnimationHelper;
impl crate::newgrf_animation_base::AnimationFrameHelper<BaseStation>
    for RoadStopAnimationFrameAnimationHelper
{
    fn get(st: *mut BaseStation, tile: TileIndex) -> u8 {
        (crate::animated_tile::services().road_frame)(st, tile.0)
    }
    fn set(st: *mut BaseStation, tile: TileIndex, frame: u8) -> bool {
        (crate::animated_tile::services().set_road_frame)(st, tile.0, frame)
    }
}
/// Helper class for animation control.
pub(crate) struct RoadStopAnimationBase;
impl crate::newgrf_animation_base::AnimationBase for RoadStopAnimationBase {
    type Tspec = RoadSpec;
    type Tobj = BaseStation;
    type Textra = i32;
    type Tframehelper = RoadStopAnimationFrameAnimationHelper;
    type CallbackMasks = RoadStopCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_STATION_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: RoadStopCallbackMask = RoadStopCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: RoadStopCallbackMask = RoadStopCallbackMask::AnimationNextFrame;

    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        roadstopspec: *const RoadSpec,
        st: *mut BaseStation,
        tile: TileIndex,
        extra_data: i32,
    ) -> u16 {
        get_anim_road_stop_callback(callback, param1, param2, roadstopspec, st, tile, extra_data)
    }
    fn animation_speed(spec: *const RoadSpec) -> u8 {
        (specs().road_stop().animated().speed)(spec)
    }
    fn animation_frames(spec: *const RoadSpec) -> u8 {
        (specs().road_stop().animated().frames)(spec)
    }
    fn animation_status(spec: *const RoadSpec) -> crate::newgrf_animation_type::AnimationStatus {
        (specs().road_stop().animated().status)(spec)
    }
    fn callback_mask(spec: *const RoadSpec) -> RoadStopCallbackMasks {
        RoadStopCallbackMasks((specs().road_stop().animated().callback_mask)(spec) as u8)
    }
    fn grffile(spec: *const RoadSpec) -> *const crate::newgrf::GRFFile {
        (specs().road_stop().grffile)(spec)
    }
    fn grfid(spec: *const RoadSpec) -> u32 {
        (specs().road_stop().grfid)(spec)
    }
}
/// The spec tables, through the animation table's road-stop resolver table.
fn specs<'a>() -> &'a Specs {
    unsafe { (*crate::animated_tile::roadstop_resolver_services()).shared() }.specs()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_allocate(
    spec: *const RoadSpec,
    st: *mut BaseStation,
    s: *const Services,
) -> i16 {
    if spec.is_null() {
        return 0;
    }
    if st.is_null() {
        return 1;
    }
    let s = unsafe { &*s };
    let count = unsafe { (s.spec_count)(st) };
    let limit = crate::newgrf_roadstop::NUM_ROADSTOPSPECS_PER_STATION;
    for i in 1..count.min(limit) {
        if unsafe { (s.slot_spec)(st, i) } == spec {
            return i as i16;
        }
    }
    let mut i = 1;
    while i < count && i < limit {
        let slot = unsafe { (s.slot_vacancy)(st, i) };
        if slot.spec.is_null() && slot.grfid == 0 {
            break;
        }
        i += 1;
    }
    if i == limit { -1 } else { i as i16 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_cache(st: *mut BaseStation, s: *const Services) {
    let s = unsafe { &*s };
    let mut animation = 0;
    let mut cargo = 0;
    unsafe {
        (s.set_cached)(st, 0, 0);
    }
    for i in 0..unsafe { (s.spec_count)(st) } {
        let spec = unsafe { (s.slot_spec)(st, i) };
        if spec.is_null() {
            continue;
        }
        let triggers = unsafe { (s.spec_triggers)(spec) };
        animation |= triggers.animation;
        cargo |= triggers.cargo;
        unsafe {
            (s.set_cached)(st, animation, cargo);
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_assign(
    spec: *const RoadSpec,
    st: *mut BaseStation,
    index: u8,
    s: *const Services,
) {
    if index == 0 {
        return;
    }
    let services = unsafe { &*s };
    if usize::from(index) >= unsafe { (services.spec_count)(st) } {
        unsafe {
            (services.resize)(st, usize::from(index) + 1);
        }
    }
    unsafe {
        (services.set_slot)(
            st,
            index,
            spec,
            (services.shared().specs().road_stop().grfid)(spec),
            (services.shared().specs().road_stop().local_id)(spec),
        );
        openttd_rust_roadstop_cache(st, s);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_deallocate(
    st: *mut BaseStation,
    index: u8,
    s: *const Services,
) {
    if index == 0 {
        return;
    }
    let services = unsafe { &*s };
    for i in 0..unsafe { (services.tile_count)(st) } {
        let tile = unsafe { (services.tile)(st, i) };
        if unsafe { (services.index)(tile) } == u32::from(index) {
            return;
        }
    }
    unsafe {
        (services.set_slot)(st, index, ptr::null(), 0, 0);
    }
    let count = unsafe { (services.spec_count)(st) };
    if usize::from(index) == count - 1 {
        let mut num = count - 1;
        while num > 0 {
            if unsafe { (services.slot_grfid)(st, num) } != 0 {
                break;
            }
            num -= 1;
        }
        if num > 0 {
            unsafe {
                (services.resize)(st, num + 1);
            }
        } else {
            unsafe {
                (services.clear)(st);
                (services.set_cached)(st, 0, 0);
            }
            return;
        }
    }
    unsafe {
        openttd_rust_roadstop_cache(st, s);
    }
}
pub const NUM_ROADSTOPSPECS_PER_STATION: usize = 63;
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_randomise(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo: u8,
    s: *const Services,
) {
    let s = unsafe { &*s };
    let cached = unsafe { (s.cached_cargo)(st) };
    if cached == 0 || (cargo < NUM_CARGO && cached & (1u64 << cargo) == 0) {
        return;
    }
    let waiting = unsafe { (s.waiting)(st) } | (1 << trigger);
    unsafe {
        (s.set_waiting)(st, waiting);
    }
    let empty_mask = if trigger == SRT_CARGO_TAKEN {
        crate::newgrf_station::get_empty_mask(st).0
    } else {
        0
    };
    let mut whole_reseed = 0;
    let mut used = 0;
    let mut process = |tile| {
        let spec = unsafe { openttd_rust_roadstop_spec(tile, s) };
        if spec.is_null() {
            return;
        }
        let triggers = unsafe { (s.spec_cargo)(spec) };
        if trigger == SRT_CARGO_TAKEN && triggers & !empty_mask != 0 {
            return;
        }
        if cargo < NUM_CARGO && triggers & (1u64 << cargo) == 0 {
            return;
        }
        let c = state(
            spec,
            st,
            tile,
            crate::road_type::INVALID_ROADTYPE,
            (s.shared().station_type)(tile).0,
            (s.shared().station_gfx)(tile),
            s,
        );
        let reseed = unsafe { (s.resolve_reseed)(&raw const c, (s.waiting)(st)) };
        used |= reseed.used;
        if reseed.reseed != 0 {
            whole_reseed |= reseed.reseed;
            let mask = reseed.reseed >> 16;
            let bits = u32::from(unsafe { (s.tile_random)(st, tile) });
            let bits = (bits & !mask) | (s.random() & mask);
            unsafe {
                (s.set_tile_random)(st, tile, bits as u8);
            }
            (s.shared().mark_dirty)(tile);
        }
    };
    if trigger == SRT_NEW_CARGO || trigger == SRT_CARGO_TAKEN {
        for i in 0..unsafe { (s.tile_count)(st) } {
            process(unsafe { (s.tile)(st, i) });
        }
    } else {
        process(tile);
    }
    unsafe {
        (s.set_waiting)(st, (s.waiting)(st) & !used);
    }
    if whole_reseed & 0xffff != 0 {
        let bits = u32::from(unsafe { (s.random_bits)(st) }) & !whole_reseed;
        unsafe {
            (s.set_random_bits)(st, bits as u16);
        }
        unsafe {
            (s.set_random_bits)(st, (bits | (s.random() & whole_reseed)) as u16);
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRoadStopResolverState" ["station_service"] => State { station, spec, root, town_scope, tile, roadtype, kind => type, view, cargo, };
    "OpenTTDRoadStopSpecKey" ["station_service"] => SpecKey { grfid, local_id, };
    "OpenTTDRoadStopSpecVacancy" ["station_service"] => SpecVacancy { spec, grfid, };
    "OpenTTDRoadStopSpecTriggers" ["station_service"] => SpecTriggers { animation, cargo, };
    "OpenTTDRoadStopReseed" ["station_service"] => Reseed { reseed, used, };
    "OpenTTDRoadStopResolverServices" ["station_service"] => Services { rebind, base_scope, build_date, by_tile, cached_cargo, clear, company, custom, facilities, frame, group, group_cargo, group_count, index, is_station, make_town, owner, random_bits, resize, resolve_callback, resolve_reseed, set_cached, set_random_bits, set_slot, set_tile_random, set_waiting, shared, slot_grfid, slot_key, slot_spec, slot_vacancy, spec_cargo, spec_count, spec_triggers, station_id, tile, tile_count, tile_random, town, town_tile, waiting, };
}

/// Per-file definition limit from `newgrf_roadstop.h`.
pub(crate) const NUM_ROADSTOPS_PER_GRF: u32 = u16::MAX as u32 - 1;

/// Native road-stop class index, retaining every original uint16 value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopClassID(pub u16);
impl RoadStopClassID {
    /// Lowest valid class index.
    pub const ROADSTOP_CLASS_BEGIN: Self = Self(0);
    /// Default road-stop class.
    pub const ROADSTOP_CLASS_DFLT: Self = Self(0);
    /// Waypoint class.
    pub const ROADSTOP_CLASS_WAYP: Self = Self(1);
    /// Maximum number of classes.
    pub const ROADSTOP_CLASS_MAX: Self = Self(u16::MAX);
}
/// Default road-stop class label.
pub const ROADSTOP_CLASS_LABEL_DEFAULT: u32 = u32::from_be_bytes(*b"DFLT");
/// Waypoint road-stop class label.
pub const ROADSTOP_CLASS_LABEL_WAYPOINT: u32 = u32::from_be_bytes(*b"WAYP");

/// `RoadStopClass`: the class registry of the road stop specs.
pub(crate) type RoadStopClass = crate::newgrf_class::NewGRFClass<crate::station_cmd::RoadSpec>;

static ROADSTOP_REGISTRY: GameState<Registry<crate::station_cmd::RoadSpec>> =
    GameState::new(Registry::new());
static ROADSTOP_SERVICES: GameState<
    *const crate::newgrf_class::Services<crate::station_cmd::RoadSpec>,
> = GameState::new(std::ptr::null());
impl ClassSpec for crate::station_cmd::RoadSpec {
    type Index = crate::newgrf_roadstop::RoadStopClassID;
    type Triggers = u16;
    const SPEC_SERVICES: fn(&Specs) -> &SpecServices<Self, Self::Triggers> = Specs::road_stop;
    fn registry() -> *mut Registry<Self> {
        ROADSTOP_REGISTRY.get()
    }
    fn services_slot() -> &'static GameState<*const crate::newgrf_class::Services<Self>> {
        &ROADSTOP_SERVICES
    }
    /// `RoadStopClass::IsUIAvailable`.
    fn is_ui_available(_class: crate::newgrf_class::ClassRef<Self>, _index: u32) -> bool {
        true
    }
    /// `RoadStopClass::InsertDefaults`.
    fn insert_defaults() {
        const MAX: RoadStopClassID = RoadStopClassID::ROADSTOP_CLASS_MAX;
        /* Set up initial data */
        RoadStopClass::get(RoadStopClass::allocate(ROADSTOP_CLASS_LABEL_DEFAULT, MAX))
            .set_name(STR_STATION_CLASS_DFLT);
        // SAFETY: A null spec is inserted with no store.
        unsafe {
            RoadStopClass::get(RoadStopClass::allocate(ROADSTOP_CLASS_LABEL_DEFAULT, MAX))
                .insert(std::ptr::null_mut());
        }
        RoadStopClass::get(RoadStopClass::allocate(ROADSTOP_CLASS_LABEL_WAYPOINT, MAX))
            .set_name(STR_STATION_CLASS_WAYP);
        // SAFETY: As above.
        unsafe {
            RoadStopClass::get(RoadStopClass::allocate(ROADSTOP_CLASS_LABEL_WAYPOINT, MAX))
                .insert(std::ptr::null_mut());
        }
    }
}

/// Availability restriction in a road-stop spec; distinct from `RoadStopType`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopAvailabilityType(pub u8);
impl RoadStopAvailabilityType {
    /// Passenger (bus) stops only.
    pub const ROADSTOPTYPE_PASSENGER: Self = Self(0);
    /// Freight (truck) stops only.
    pub const ROADSTOPTYPE_FREIGHT: Self = Self(1);
    /// Both types of station road stop.
    pub const ROADSTOPTYPE_ALL: Self = Self(2);
    /// End of the valid availability range.
    pub const ROADSTOPTYPE_END: Self = Self(3);
}

/// Native road-stop draw mode bit position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopDrawMode(pub u8);
#[allow(non_upper_case_globals)]
impl RoadStopDrawMode {
    /// Bay stops: draw the road itself.
    pub const Road: Self = Self(0);
    /// Drive-through stops: draw the road overlay, e.g. pavement.
    pub const Overlay: Self = Self(1);
    /// Waypoints: draw the sprite-layout ground tile on top of the road.
    pub const WaypGround: Self = Self(2);
}
/// Native road-stop draw mode set, retaining all byte values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopDrawModes(pub u8);
impl RoadStopDrawModes {
    /// Native `EnumBitSet::Test`.
    #[must_use]
    pub const fn test(self, mode: RoadStopDrawMode) -> bool {
        (self.0 as u64) & (1_u64 << mode.0) != 0
    }
}

/// Native road-stop specification flag bit position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopSpecFlag(pub u8);
#[allow(non_upper_case_globals)]
impl RoadStopSpecFlag {
    /// Callback 141 needs random bits.
    pub const Cb141RandomBits: Self = Self(0);
    /// Do not show catenary.
    pub const NoCatenary: Self = Self(2);
    /// Stop is drive-through only.
    pub const DriveThroughOnly: Self = Self(3);
    /// No automatic road connection.
    pub const NoAutoRoadConnection: Self = Self(4);
    /// Only show in the road build menu.
    pub const RoadOnly: Self = Self(5);
    /// Only show in the tram build menu.
    pub const TramOnly: Self = Self(6);
    /// Read draw mode from register 0x100.
    pub const DrawModeRegister: Self = Self(8);
}
/// Native uint8 specification flags, including unnamed bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopSpecFlags(pub u8);
impl RoadStopSpecFlags {
    /// Native `EnumBitSet::Test`.
    #[must_use]
    pub const fn test(self, flag: RoadStopSpecFlag) -> bool {
        (self.0 as u64) & (1_u64 << flag.0) != 0
    }
}

/// Native road-stop view, retaining every original byte value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopView(pub u8);
impl RoadStopView {
    /// Bay road stop facing northeast.
    pub const RSV_BAY_NE: Self = Self(0);
    /// Bay road stop facing southeast.
    pub const RSV_BAY_SE: Self = Self(1);
    /// Bay road stop facing southwest.
    pub const RSV_BAY_SW: Self = Self(2);
    /// Bay road stop facing northwest.
    pub const RSV_BAY_NW: Self = Self(3);
    /// Drive-through stop on the X axis.
    pub const RSV_DRIVE_THROUGH_X: Self = Self(4);
    /// Drive-through stop on the Y axis.
    pub const RSV_DRIVE_THROUGH_Y: Self = Self(5);
}

/// `RoadStopSpec::GetBuildCost`: get the cost for building a road stop of
/// this type. The command table reads the spec's `build_cost_multiplier` and
/// its GRF file's price shift.
pub(crate) fn get_build_cost(
    s: &crate::station_cmd::CommandServicesTable,
    spec: *const RoadSpec,
    category: crate::economy_type::Price,
) -> i64 {
    let cost = (s.road_spec_build_cost)(spec, category.0);
    crate::economy_func::get_price_raw(
        u32::from(category.0),
        u32::from(cost.multiplier),
        cost.shift,
        -4,
    )
}

/// `RoadStopSpec::GetClearCost`: get the cost for clearing a road stop of
/// this type. The command table reads the spec's `clear_cost_multiplier` and
/// its GRF file's price shift.
pub(crate) fn get_clear_cost(
    s: &crate::station_cmd::CommandServicesTable,
    spec: *const RoadSpec,
    category: crate::economy_type::Price,
) -> i64 {
    let cost = (s.road_spec_clear_cost)(spec, category.0);
    crate::economy_func::get_price_raw(
        u32::from(category.0),
        u32::from(cost.multiplier),
        cost.shift,
        -4,
    )
}
