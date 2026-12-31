/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_roadstop.h` and `newgrf_roadstop.cpp`: handling of `NewGRF` road stops. [`RoadStopSpecRef`]
//! is what the windows that build stops read of a spec.
//! Submodule `draw` has the drawing functions.
//!
//! # The resolver
//!
//! [`RoadStopScopeResolver`] is the original's scope as one record that both languages use in
//! place: a Rust caller builds it inside its own [`RoadStopResolverObject`], and the C++
//! `RoadStopScopeResolver` embeds it for the debug window and the fixtures
//! that still build the C++ object. The scope's functions take the record on either path; the
//! town scope is built on first use, in the Rust object's own member or in the C++ object's
//! `std::optional`.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex, and the road-stop table is installed before any
//! entry, from game start. A scope's station is null or a live `BaseStation`, and its spec and
//! the spec's `GRFFile` are live for the evaluation: the loader's reset, which can run during a
//! game through `ReloadNewGRFData`, runs outside every resolver entry. A scope's record is live
//! for its object's evaluation, which may reenter a scope function with the same record, so the
//! record is read through its pointer and no Rust reference to it lives across a call; a body
//! that no reentry writes may copy the fields it reads once at its start.
use crate::base_station_base::{
    self, BaseStation, SpecMapping, Station, custom_roadstop_tile_data, roadstop_speclist,
};
use crate::bridge_type::BridgeableTileInfo;
use crate::cargo_type::{CargoType, CargoTypes, is_valid_cargo_type};
use crate::company_func::current_company;
use crate::engine::bindings::GrfProps;
use crate::game_state::GameState;
use crate::house::HouseZone;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::math::{clamp_to_u8, clamp_to_u16};
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_animation_type::StationAnimationInfo;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, RoadStopCallbackMask, RoadStopCallbackMasks,
};
use crate::newgrf_class::{ClassRef, ClassSpec, Registry};
use crate::newgrf_commons::{CargoGRFFileProps, convert_8bit_boolean_callback, get_nearby_tile};
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass,
    ScopeData, ScopeResolver, SpecializedResolverObject, VarSpriteGroupScope,
};
use crate::newgrf_station::{clamp_build_date, is_waypoint_class};
use crate::picker_gui::class_index_of;
use crate::random_func;
use crate::raw_field::read_field;
use crate::road::availability::{road_type_is_road, road_type_is_tram};
use crate::road_type::{RoadTramType, RoadType};
use crate::services::Services as Shared;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::strings_type::StringID;
use crate::viewport::mark_tile_dirty_by_tile;

use crate::station_type::{
    RoadStopType, StationAnimationTrigger, StationAnimationTriggers, StationRandomTrigger,
    StationRandomTriggers, StationType,
};
use crate::table::strings::{STR_STATION_CLASS_DFLT, STR_STATION_CLASS_WAYP};
use crate::tile_type::TileIndex;
use crate::timer_game_common::calendar_date;
use crate::town::Town;
use crate::town::resolver::{NativeTownHolder, TownHolder, TownScope};
use std::{ffi::c_void, ptr};

pub(crate) mod draw;

/// Maximum number of parts per station.
pub(crate) const NUM_ROADSTOPSPECS_PER_STATION: u32 = 63;

crate::abi::shared_records! {
    fn abi_record;
    /// `RoadStopScopeResolver`: scope resolver for road stops. The C++ `RoadStopScopeResolver`
    /// embeds it.
    #[derive(Clone, Copy)]
    "OpenTTDRoadStopScopeResolver" ["roadstop_resolver"] => pub struct RoadStopScopeResolver {
        /// %Tile of the station.
        pub tile: TileIndex => "TileIndex",
        /// Instance of the station.
        pub st: *mut BaseStation => "OpenTTDBaseStation *",
        /// Station (type) specification.
        pub roadstopspec: *const RoadStopSpec => "const RoadStopSpec *",
        /// Type of cargo of the station.
        pub cargo_type: CargoType => "CargoType",
        /// Station type.
        pub r#type: StationType => "StationType",
        /// Station axis.
        pub view: u8 => "uint8_t",
        /// Road type (used when no tile)
        pub roadtype: RoadType => "RoadType",
    }
    /// `RoadStopSpec`: road stop specification. The members of its `NewGRFSpecBase` base
    /// come first.
    "RoadStopSpec" ["road_stop_spec"] => pub struct RoadStopSpec {
        /// Class index of this spec, invalid until class is allocated.
        pub class_index: RoadStopClassID => "RoadStopClassID",
        /// Index within class of this spec, invalid until inserted into class.
        pub index: u16,
        /// Link to `NewGRF`.
        pub grf_prop: GrfProps => "OpenTTDEngineGRFProps",
        /// Name of this stop.
        pub name: StringID => "StringID",
        /// The kinds of stop this spec may build.
        pub stop_type: RoadStopAvailabilityType => "RoadStopAvailabilityType",
        /// The parts of the stop and the road to draw.
        pub draw_mode: RoadStopDrawModes => "RoadStopDrawModes",
        /// Bitmask of road stop callbacks that have to be called.
        pub callback_mask: RoadStopCallbackMasks => "RoadStopCallbackMasks",
        /// The flags.
        pub flags: RoadStopSpecFlags => "RoadStopSpecFlags",
        /// Bitmask of cargo types which cause trigger re-randomizing.
        pub cargo_triggers: CargoTypes => "CargoTypes",
        /// The animation information.
        pub animation: StationAnimationInfo => "AnimationInfo<StationAnimationTriggers>",
        /// Build cost multiplier per tile.
        pub build_cost_multiplier: u8,
        /// Clear cost multiplier per tile.
        pub clear_cost_multiplier: u8,
        /// Per tile layout bridge information.
        pub bridgeable_info: [BridgeableTileInfo; 6] => "std::array<BridgeableTileInfo, 6>",
        /// The badges.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
}

impl crate::engine::bindings::CargoGrfPropsSpec for RoadStopSpec {
    fn grf_prop_of(spec: *const Self) -> crate::engine::bindings::GrfPropsRef {
        crate::engine::bindings::GrfPropsRef(
            spec.wrapping_byte_add(std::mem::offset_of!(Self, grf_prop))
                .cast_mut()
                .cast(),
        )
    }
}

/// The road-stop table, which C++ fills.
#[repr(C)]
pub struct Services {
    /// `RoadStopResolverObject::town_scope` of a C++ object: its scope, or null.
    pub(crate) existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `RoadStopResolverObject::town_scope.emplace(*this, t, readonly)` of a C++ object.
    pub(crate) make_town: unsafe extern "C" fn(*mut c_void, *mut Town, bool) -> *mut c_void,
    /// The shared table.
    pub(crate) shared: *const Shared,
}

static REGISTRY: GameState<*const Services> = GameState::new(ptr::null());

/// Install the road-stop table, returning the previous one.
///
/// # Safety
/// `native` is null or a table that lives until it is exchanged again.
#[allow(unsafe_code, reason = "installs the caller's process-lifetime table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_resolver_exchange(
    native: *const Services,
) -> *const Services {
    exchange(native)
}

/// Install `native`, returning the previous table;
/// [`openttd_rust_roadstop_resolver_exchange`]'s body. The previous table is never
/// dereferenced, and `services` reads the installed one under the module's contract.
pub(crate) fn exchange(native: *const Services) -> *const Services {
    REGISTRY.exchange(native)
}

/// The road-stop table.
#[allow(
    unsafe_code,
    reason = "the installed table, under the module's contract"
)]
pub(crate) fn services<'a>() -> &'a Services {
    // SAFETY: The module's contract: the table is installed before any entry.
    unsafe { REGISTRY.table() }
}

impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &Shared {
        // SAFETY: C++ points it at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}

impl RoadStopScopeResolver {
    /// `RoadStopScopeResolver::RoadStopScopeResolver`: `st` is the instance of the station,
    /// `roadstopspec` the station (type) specification, `tile` the %Tile of the station,
    /// `roadtype` the road type (used when no tile), `r#type` the station type and `view` the
    /// station axis. The caller writes the original's default view, `0`.
    pub(crate) const fn new(
        st: *mut BaseStation,
        roadstopspec: *const RoadStopSpec,
        tile: TileIndex,
        roadtype: RoadType,
        r#type: StationType,
        view: u8,
    ) -> Self {
        Self {
            tile,
            st,
            roadstopspec,
            cargo_type: CargoType::from_base(0),
            r#type,
            view,
            roadtype,
        }
    }
}

/// `RoadStopScopeResolver::GetRandomBits`.
///
/// # Safety
/// `scope` is a live record.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_random_bits(scope: *const RoadStopScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let (st, tile) = unsafe { ((*scope).st, (*scope).tile) };
    if st.is_null() {
        return 0;
    }

    let mut bits = u32::from(base_station_base::random_bits(st));
    if tile != TileIndex::INVALID_TILE && Station::is_expected(st) {
        bits |= u32::from(base_station_base::get_road_stop_random_bits(st, tile)) << 16;
    }
    bits
}

/// `RoadStopScopeResolver::GetRandomTriggers`.
///
/// # Safety
/// `scope` is a live record.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_random_triggers(scope: *const RoadStopScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    let st = unsafe { (*scope).st };
    if st.is_null() {
        0
    } else {
        u32::from(base_station_base::waiting_random_triggers(st).base())
    }
}

/// `st->town`, or `ClosestTownFromTile(tile, UINT_MAX)` where there is no station: the town
/// variables `0x45` and `0x46` read.
fn variable_town(shared: &Shared, st: *mut BaseStation, tile: TileIndex) -> *const Town {
    if st.is_null() {
        crate::town::spatial::closest_town_from_tile(shared, tile, u32::MAX)
    } else {
        base_station_base::town(st)
    }
}

/// `RoadStopScopeResolver::GetVariable`: the variable `variable` with `parameter` of the scope
/// `scope` of the object `ro`; `available` is set to false where the variable does not exist.
///
/// # Safety
/// `scope` and `ro` are the evaluating object's live records and `available` is writable.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::too_many_lines,
    reason = "one arm for each variable of the original's switch"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetNearbyTile(parameter, ...) and BaseStation::GetNewGRFVariable(..., parameter, ...) keep the original's implicit uint32_t to uint8_t conversions"
)]
pub(crate) unsafe fn get_variable(
    scope: *mut RoadStopScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let s = services();
    let shared = s.shared();
    let world = World::new(shared);
    // SAFETY: The caller's contract. The scope's fields are read once here: no road stop
    // variable writes the scope, so each later read in the original sees these values.
    let (this_tile, st, roadstopspec, this_type, view, this_roadtype) = unsafe {
        (
            (*scope).tile,
            (*scope).st,
            (*scope).roadstopspec,
            (*scope).r#type,
            (*scope).view,
            (*scope).roadtype,
        )
    };
    // SAFETY: The caller's contract: a resolver's file is live while it resolves.
    let grffile = || unsafe { GRFFileRef::of(shared, (*ro).grffile) };
    let station_index = || base_station_base::index(st);

    let get_road_type_variable = |rtt: RoadTramType| -> u32 {
        let rt = if this_tile == TileIndex::INVALID_TILE {
            if crate::road::get_road_tram_type(this_roadtype) == rtt {
                this_roadtype
            } else {
                RoadType::INVALID_ROADTYPE
            }
        } else {
            world.get_road_type(this_tile, rtt)
        };
        if rt == RoadType::INVALID_ROADTYPE {
            0xFFFF_FFFF
        } else {
            u32::from(crate::type_registry::get_reverse_road_type_translation(
                rt,
                // SAFETY: A spec's file is live while the spec is.
                unsafe { GRFFileRef::new(shared, (*roadstopspec).grf_prop.grffile.cast()) },
            ))
        }
    };

    match variable {
        /* View/rotation */
        0x40 => return u32::from(view),

        /* Stop type: 0: bus, 1: truck, 2: waypoint */
        0x41 => {
            if this_type == StationType::Bus {
                return 0;
            }
            if this_type == StationType::Truck {
                return 1;
            }
            return 2;
        }

        /* Terrain type */
        0x42 => {
            return if this_tile == TileIndex::INVALID_TILE {
                0
            } else {
                u32::from(world.tile_slope(this_tile).to_underlying()) << 8
                    | crate::newgrf_commons::get_terrain_type(
                        &world,
                        this_tile,
                        crate::newgrf_commons::TileContext::TCX_NORMAL,
                    )
            };
        }

        /* Road type */
        0x43 => return get_road_type_variable(RoadTramType::RTT_ROAD),

        /* Tram type */
        0x44 => return get_road_type_variable(RoadTramType::RTT_TRAM),

        /* Town zone and Manhattan distance of closest town */
        0x45 => {
            if this_tile == TileIndex::INVALID_TILE {
                return u32::from(HouseZone::TownEdge.to_underlying()) << 16;
            }
            let town = variable_town(shared, st, this_tile);
            if town.is_null() {
                return u32::from(HouseZone::TownEdge.to_underlying()) << 16;
            }
            // SAFETY: A station's town and the closest town are live towns.
            return unsafe {
                u32::from(
                    crate::town::get_town_radius_group(town, this_tile, world.dimensions)
                        .to_underlying(),
                ) << 16
                    | u32::from(clamp_to_u16(i64::from(
                        world
                            .dimensions
                            .distance_manhattan(this_tile, crate::town::position(town)),
                    )))
            };
        }

        /* Get square of Euclidean distance of closest town */
        0x46 => {
            if this_tile == TileIndex::INVALID_TILE {
                return 0;
            }
            let town = variable_town(shared, st, this_tile);
            if town.is_null() {
                return 0;
            }
            // SAFETY: As `0x45`.
            return world
                .dimensions
                .distance_square(this_tile, unsafe { crate::town::position(town) });
        }

        /* Company information */
        0x47 => {
            return crate::newgrf_commons::get_company_info(
                shared,
                if st.is_null() {
                    current_company()
                } else {
                    base_station_base::owner(st)
                },
                ptr::null(),
            );
        }

        /* Animation frame */
        0x49 => {
            return if this_tile == TileIndex::INVALID_TILE {
                0
            } else {
                u32::from(base_station_base::get_road_stop_animation_frame(
                    st, this_tile,
                ))
            };
        }

        /* Misc info */
        0x50 => {
            let mut result: u32 = 0;
            if this_tile == TileIndex::INVALID_TILE {
                crate::bitmath_func::set_bit(&mut result, 4);
            }
            return result;
        }

        /* Variables which use the parameter */
        /* Variables 0x60 to 0x65 and 0x69 are handled separately below */

        /* Animation frame of nearby tile */
        0x66 => {
            if this_tile == TileIndex::INVALID_TILE {
                return u32::MAX;
            }
            let mut tile = this_tile;
            if parameter != 0 {
                tile = get_nearby_tile(
                    &world,
                    parameter as u8,
                    tile,
                    true,
                    crate::direction_type::Axis::INVALID_AXIS,
                );
            }
            return if world.is_any_road_stop_tile(tile)
                && world.get_station_index(tile) == station_index()
            {
                u32::from(base_station_base::get_road_stop_animation_frame(st, tile))
            } else {
                u32::MAX
            };
        }

        /* Land info of nearby tile */
        0x67 => {
            if this_tile == TileIndex::INVALID_TILE {
                return 0;
            }
            let mut tile = this_tile;
            if parameter != 0 {
                // only perform if it is required
                tile = get_nearby_tile(
                    &world,
                    parameter as u8,
                    tile,
                    true,
                    crate::direction_type::Axis::INVALID_AXIS,
                );
            }
            return crate::newgrf_commons::get_nearby_tile_information(
                &world,
                tile,
                grffile().grf_version() >= 8,
            );
        }

        /* Road stop info of nearby tiles */
        0x68 => {
            if this_tile == TileIndex::INVALID_TILE {
                return 0xFFFF_FFFF;
            }
            let nearby_tile = get_nearby_tile(
                &world,
                parameter as u8,
                this_tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            );

            if !world.is_any_road_stop_tile(nearby_tile) {
                return 0xFFFF_FFFF;
            }

            let grfid = roadstop_speclist(st)
                .get(world.get_custom_road_stop_spec_index(this_tile) as usize)
                .grfid;
            let same_orientation =
                world.get_station_gfx(this_tile) == world.get_station_gfx(nearby_tile);
            let same_station = world.get_station_index(nearby_tile) == station_index();
            let mut res = u32::from(world.get_station_gfx(nearby_tile).base()) << 12
                | u32::from(!same_orientation) << 11
                | u32::from(same_station) << 10;
            let r#type =
                world.asserted(move |m| crate::station_map::get_station_type(m, nearby_tile));
            if r#type == StationType::Truck {
                res |= 1 << 16;
            }
            if r#type == StationType::RoadWaypoint {
                res |= 2 << 16;
            }
            if r#type == this_type {
                crate::bitmath_func::set_bit(&mut res, 20);
            }

            if world.is_custom_road_stop_spec_index(nearby_tile) {
                let base = BaseStation::get_by_tile(&world, nearby_tile);
                let index = world.get_custom_road_stop_spec_index(nearby_tile) as usize;
                let sm_grfid = roadstop_speclist(base).get(index).grfid;
                let sm_localidx = roadstop_speclist(base).get(index).localidx;
                res |= 1 << if sm_grfid == grfid { 8 } else { 9 }
                    | u32::from(clamp_to_u8(i64::from(sm_localidx)));
            }
            return res;
        }

        /* GRFID of nearby road stop tiles */
        0x6A => {
            if this_tile == TileIndex::INVALID_TILE {
                return 0xFFFF_FFFF;
            }
            let nearby_tile = get_nearby_tile(
                &world,
                parameter as u8,
                this_tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            );

            if !world.is_any_road_stop_tile(nearby_tile) {
                return 0xFFFF_FFFF;
            }
            if !world.is_custom_road_stop_spec_index(nearby_tile) {
                return 0;
            }

            let base = BaseStation::get_by_tile(&world, nearby_tile);
            return roadstop_speclist(base)
                .get(world.get_custom_road_stop_spec_index(nearby_tile) as usize)
                .grfid;
        }

        /* 16 bit road stop ID of nearby tiles */
        0x6B => {
            if this_tile == TileIndex::INVALID_TILE {
                return 0xFFFF_FFFF;
            }
            let nearby_tile = get_nearby_tile(
                &world,
                parameter as u8,
                this_tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            );

            if !world.is_any_road_stop_tile(nearby_tile) {
                return 0xFFFF_FFFF;
            }
            if !world.is_custom_road_stop_spec_index(nearby_tile) {
                return 0xFFFE;
            }

            let grfid = roadstop_speclist(st)
                .get(world.get_custom_road_stop_spec_index(this_tile) as usize)
                .grfid;

            let base = BaseStation::get_by_tile(&world, nearby_tile);
            let index = world.get_custom_road_stop_spec_index(nearby_tile) as usize;
            if roadstop_speclist(base).get(index).grfid == grfid {
                return u32::from(roadstop_speclist(base).get(index).localidx);
            }

            return 0xFFFE;
        }

        0x7A => {
            return crate::newgrf_badge::get_badge_variable_result(
                grffile(),
                // SAFETY: The module's contract: the badge vector of a live spec, borrowed
                // for the search alone, which makes no call.
                unsafe { (*roadstopspec).badges.as_slice() },
                parameter,
            );
        }

        // facilities
        0xF0 => {
            return if st.is_null() {
                0
            } else {
                u32::from(base_station_base::facilities(st).base())
            };
        }

        // build date
        0xFA => {
            return clamp_build_date(if st.is_null() {
                calendar_date()
            } else {
                base_station_base::build_date(st)
            });
        }

        _ => {}
    }

    if !st.is_null() {
        // SAFETY: The caller's contract.
        return unsafe {
            crate::newgrf_station::base_station_get_newgrf_variable(
                st,
                ro,
                variable,
                parameter as u8,
                available,
            )
        };
    }

    // SAFETY: The caller's contract.
    unsafe { available.write(false) };
    u32::MAX
}

/// `RoadStopScopeResolver::GetVariable`, for the C++ scope.
///
/// # Safety
/// As [`get_variable`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_variable(
    scope: *mut RoadStopScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { get_variable(scope, ro, variable, parameter, available) }
}

/// `RoadStopResolverObject`: road stop resolver.
pub(crate) struct RoadStopResolverObject {
    /// The base resolver.
    base: SpecializedResolverObject<StationRandomTriggers>,
    /// The stop scope resolver.
    roadstop_scope: RoadStopScopeResolver,
    /// The town scope resolver (created on the first call).
    pub(crate) town_scope: Option<TownScope>,
}

impl RoadStopResolverObject {
    /// `RoadStopResolverObject::RoadStopResolverObject`: the object over `roadstop_scope`,
    /// which the caller builds with the original's scope arguments, for the callback
    /// `callback` with `param1` and `param2`. The caller writes the original's defaults,
    /// `CBID_NO_CALLBACK`, `0` and `0`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn new(
        roadstop_scope: RoadStopScopeResolver,
        callback: CallbackID,
        param1: u32,
        param2: u32,
    ) -> Self {
        let mut object = Self {
            base: SpecializedResolverObject::new(ResolverObject::new(
                read_field!(roadstop_scope.roadstopspec, grf_prop.grffile).cast(),
                callback,
                param1,
                param2,
            )),
            roadstop_scope,
            town_scope: None,
        };
        // SAFETY: The object's own records; the caller's station is null or live.
        unsafe {
            road_stop_resolver_object_body(
                &raw mut object.base.base,
                &raw mut object.roadstop_scope,
            );
        }
        object
    }

    /// `SpecializedResolverObject::SetWaitingRandomTriggers`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn set_waiting_random_triggers(&mut self, triggers: StationRandomTriggers) {
        // SAFETY: The object's own record.
        unsafe {
            SpecializedResolverObject::set_waiting_random_triggers(&raw mut self.base, triggers);
        }
    }

    /// `SpecializedResolverObject::GetUsedRandomTriggers`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn get_used_random_triggers(&self) -> StationRandomTriggers {
        // SAFETY: The object's own record.
        unsafe { SpecializedResolverObject::get_used_random_triggers(&raw const self.base) }
    }
}

impl ResolverObjectMethods<'static> for RoadStopResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        crate::newgrf_station::services().shared().sprite_groups()
    }
    /// The record, with the road stop's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut *self).cast::<c_void>();
        self.base.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::ROAD_STOP,
                ScopeData {
                    roadstop: &raw mut self.roadstop_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::ROAD_STOP, state)
        };
        &raw mut self.base.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base.base
    }
}

/// `RoadStopResolverObject::RoadStopResolverObject`'s body, after the base and the stop scope
/// are built: choose the root sprite group of the record `ro` by the cargo waiting at the
/// station of `roadstop_scope`, and remember the cargo type picked.
///
/// # Safety
/// `ro` and `roadstop_scope` are the object's live records, whose station is null or live.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn road_stop_resolver_object_body(
    ro: *mut ResolverObject,
    roadstop_scope: *mut RoadStopScopeResolver,
) {
    let mut ctype = CargoGRFFileProps::SG_DEFAULT_NA;
    // SAFETY: The caller's contract.
    let (st, roadstopspec) = unsafe { ((*roadstop_scope).st, (*roadstop_scope).roadstopspec) };
    // `roadstopspec->grf_prop`, whose address every lookup below reads.
    let grf_prop =
        <RoadStopSpec as crate::engine::bindings::CargoGrfPropsSpec>::grf_prop_of(roadstopspec);

    if st.is_null() {
        /* No station, so we are in a purchase list */
        ctype = CargoGRFFileProps::SG_PURCHASE;
    } else if Station::is_expected(st) {
        // `const Station *station = Station::From(st);`
        /* Pick the first cargo that we have waiting */
        // The sorted vector, in its order; each entry is read before the count of its cargo.
        // SAFETY: The module's contract: the spec is live, and its vector does not change
        // during the game.
        let count = unsafe { (*roadstopspec).grf_prop.spritegroups.len() };
        for i in 0..count {
            // SAFETY: As above; `i` is below the count.
            let binding = unsafe { (&(*roadstopspec).grf_prop.spritegroups)[i] };
            let cargo = CargoType::from_base(binding.cargo);
            if cargo < CargoType::NUM_CARGO && crate::newgrf_station::cargo_count(st, cargo) > 0 {
                ctype = cargo;
                // SAFETY: The caller's contract; a field-sized store to the record.
                unsafe {
                    (*ro).root_spritegroup = binding.group;
                }
                break;
            }
        }
    }

    // SAFETY: The caller's contract; field-sized stores to the records.
    unsafe {
        (*ro).root_spritegroup = grf_prop.get_sprite_group(ctype);
        if (*ro).root_spritegroup.is_null() {
            ctype = CargoGRFFileProps::SG_DEFAULT;
            (*ro).root_spritegroup = grf_prop.get_sprite_group(ctype);
        }

        /* Remember the cargo type we've picked */
        (*roadstop_scope).cargo_type = ctype;
    }
}

/// `RoadStopResolverObject::RoadStopResolverObject`'s body, for the C++ object's constructor.
///
/// # Safety
/// As [`road_stop_resolver_object_body`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_resolver_object(
    ro: *mut ResolverObject,
    roadstop_scope: *mut RoadStopScopeResolver,
) {
    // SAFETY: The caller's contract.
    unsafe { road_stop_resolver_object_body(ro, roadstop_scope) };
}

/// The holder of the C++ `RoadStopResolverObject` `ro`'s town scope.
pub(crate) fn native_town_holder(ro: *mut c_void) -> NativeTownHolder {
    let s = services();
    NativeTownHolder::new(ro, s.existing_town, s.make_town)
}

/// `RoadStopResolverObject::GetTown`: get the town scope associated with a road stop, if it
/// exists. On the first call, the town scope is created (if possible), in `holder`.
///
/// # Safety
/// `roadstop_scope` is the object's live scope, whose station is null or live.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_town<H: TownHolder>(
    roadstop_scope: *const RoadStopScopeResolver,
    mut holder: H,
) -> Option<H::Scope> {
    if let Some(town) = holder.existing() {
        return Some(town);
    }
    let shared = services().shared();
    // SAFETY: The caller's contract.
    let (st, tile) = unsafe { ((*roadstop_scope).st, (*roadstop_scope).tile) };
    let t: *mut Town = if st.is_null() {
        crate::town::spatial::closest_town_from_tile(shared, tile, u32::MAX).cast_mut()
    } else {
        base_station_base::town(st).cast_mut()
    };
    if t.is_null() {
        return None;
    }
    Some(holder.emplace(t, st.is_null()))
}

/// `RoadStopResolverObject::GetTown`, for the C++ object.
///
/// # Safety
/// Live C++ road stop resolver `ro` whose scope's record is `roadstop_scope`.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_town(
    roadstop_scope: *const RoadStopScopeResolver,
    ro: *mut c_void,
) -> *mut c_void {
    // SAFETY: The caller's contract.
    unsafe { get_town(roadstop_scope, native_town_holder(ro)) }.unwrap_or(ptr::null_mut())
}

/// `RoadStopResolverObject::GetScope`'s choice: `roadstop_scope` for `VSG_SCOPE_SELF`,
/// `GetTown`'s scope for `VSG_SCOPE_PARENT` where there is a town, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn road_stop_get_scope<T>(
    scope: VarSpriteGroupScope,
    roadstop_scope: T,
    get_town: impl FnOnce() -> Option<T>,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => roadstop_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => get_town().unwrap_or(default_scope),
        _ => default_scope,
    }
}

/// `RoadStopResolverObject::GetScope`, for the C++ object's override.
///
/// # Safety
/// Live C++ road stop resolver `ro`, whose scope is `own` with the record `roadstop_scope`.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_scope(
    roadstop_scope: *const RoadStopScopeResolver,
    ro: *mut c_void,
    own: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    road_stop_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        own,
        // SAFETY: The caller's contract.
        || unsafe { get_town(roadstop_scope, native_town_holder(ro)) },
        default_scope,
    )
}

/// The parameters of `GetRoadStopCallback` but its registers, under their names and in their
/// order.
pub(crate) struct RoadStopCallbackArgs {
    /// The callback to perform.
    pub(crate) callback: CallbackID,
    /// The first parameter (var 10) of the callback.
    pub(crate) param1: u32,
    /// The second parameter (var 18) of the callback.
    pub(crate) param2: u32,
    /// The road stop's spec.
    pub(crate) roadstopspec: *const RoadStopSpec,
    /// The station, or null in the GUI.
    pub(crate) st: *mut BaseStation,
    /// The tile of the road stop.
    pub(crate) tile: TileIndex,
    /// The road type, used when there is no tile.
    pub(crate) roadtype: RoadType,
    /// The station type.
    pub(crate) r#type: StationType,
    /// The station axis.
    pub(crate) view: u8,
}

/// `GetRoadStopCallback`: perform the road stop callback `args`; `regs100` receives the
/// additional result values from registers 100+.
pub(crate) fn get_road_stop_callback(args: &RoadStopCallbackArgs, regs100: RegisterSpan) -> u16 {
    let mut object = RoadStopResolverObject::new(
        RoadStopScopeResolver::new(
            args.st,
            args.roadstopspec,
            args.tile,
            args.roadtype,
            args.r#type,
            args.view,
        ),
        args.callback,
        args.param1,
        args.param2,
    );
    object.resolve_callback(regs100)
}

/// [`get_road_stop_callback`], for the C++ facade.
///
/// # Safety
/// `roadstopspec` is live, `st` null or live, and `regs` holds `size` writable values or is
/// null with `size` zero.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::too_many_arguments,
    reason = "the C++ facade passes GetRoadStopCallback's ten parameters with the span as two"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_callback(
    callback: u16,
    param1: u32,
    param2: u32,
    roadstopspec: *const RoadStopSpec,
    st: *mut BaseStation,
    tile: u32,
    roadtype: u8,
    r#type: u8,
    view: u8,
    regs: *mut i32,
    size: usize,
) -> u16 {
    // SAFETY: The caller's contract: `regs` addresses `size` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(regs, size) };
    get_road_stop_callback(
        &RoadStopCallbackArgs {
            callback: CallbackID::from_underlying(callback),
            param1,
            param2,
            roadstopspec,
            st,
            tile: TileIndex::from_base(tile),
            roadtype: RoadType::from_underlying(roadtype),
            r#type: StationType::from_underlying(r#type),
            view,
        },
        regs100,
    )
}

/// `RoadStopAnimationFrameAnimationHelper`: the frame is the road stop's in its station.
pub(crate) struct RoadStopAnimationFrameAnimationHelper;

impl crate::newgrf_animation_base::AnimationFrameHelper<BaseStation>
    for RoadStopAnimationFrameAnimationHelper
{
    fn get(obj: *mut BaseStation, tile: TileIndex) -> u8 {
        base_station_base::get_road_stop_animation_frame(obj, tile)
    }
    fn set(obj: *mut BaseStation, tile: TileIndex, frame: u8) -> bool {
        base_station_base::set_road_stop_animation_frame(obj, tile, frame)
    }
}

/// Helper class for animation control.
pub(crate) struct RoadStopAnimationBase;

impl AnimationBase for RoadStopAnimationBase {
    type Tspec = RoadStopSpec;
    type Tobj = BaseStation;
    type Textra = i32;
    type Tframehelper = RoadStopAnimationFrameAnimationHelper;
    type CallbackMasks = RoadStopCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_STATION_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: RoadStopCallbackMask = RoadStopCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: RoadStopCallbackMask = RoadStopCallbackMask::AnimationNextFrame;

    /// `GetAnimRoadStopCallback`: wrapper for animation control, see `GetRoadStopCallback`.
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const RoadStopSpec,
        obj: *mut BaseStation,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        let world = World::new(services().shared());
        get_road_stop_callback(
            &RoadStopCallbackArgs {
                callback,
                param1,
                param2,
                roadstopspec: spec,
                st: obj,
                tile,
                roadtype: RoadType::INVALID_ROADTYPE,
                r#type: world.asserted(move |m| crate::station_map::get_station_type(m, tile)),
                view: world.get_station_gfx(tile).base(),
            },
            RegisterSpan::EMPTY,
        )
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_speed(spec: *const RoadStopSpec) -> u8 {
        read_field!(spec, animation.speed)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_frames(spec: *const RoadStopSpec) -> u8 {
        read_field!(spec, animation.frames)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn animation_status(
        spec: *const RoadStopSpec,
    ) -> crate::newgrf_animation_type::AnimationStatus {
        read_field!(spec, animation.status)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn callback_mask(spec: *const RoadStopSpec) -> RoadStopCallbackMasks {
        read_field!(spec, callback_mask)
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn grffile(spec: *const RoadStopSpec) -> *const crate::newgrf::GRFFile {
        read_field!(spec, grf_prop.grffile).cast()
    }
    #[expect(
        unsafe_code,
        reason = "field reads of a live spec, under the module's contract"
    )]
    fn grfid(spec: *const RoadStopSpec) -> u32 {
        read_field!(spec, grf_prop.grfid)
    }
}

/// `AnimateRoadStopTile`: animate the road stop tile `tile`.
pub(crate) fn animate_road_stop_tile(tile: TileIndex) {
    let Some(ss) = RoadStopSpecRef::from_ptr(get_road_stop_spec(tile)) else {
        return;
    };

    let s = services();
    RoadStopAnimationBase::animate_tile(
        ss.as_ptr(),
        BaseStation::get_by_tile(&World::new(s.shared()), tile),
        tile,
        ss.flags().test(RoadStopSpecFlag::Cb141RandomBits),
        0,
    );
}

/// `TriggerRoadStopAnimation`: trigger the animation of the road stops of `st` that `trigger`
/// with `cargo_type` reaches: every custom road stop tile of the station for the cargo and
/// acceptance triggers, else `trigger_tile`.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "uint16_t random_bits = Random() and var18_extra |= cargo_map[cargo_type] << 8 keep the original's implicit narrowing"
)]
pub(crate) fn trigger_road_stop_animation(
    st: *mut BaseStation,
    trigger_tile: TileIndex,
    trigger: StationAnimationTrigger,
    cargo_type: CargoType,
) {
    native_assert!(!st.is_null());

    let s = services();

    /* Check the cached animation trigger bitmask to see if we need
     * to bother with any further processing. */
    if !base_station_base::cached_roadstop_anim_triggers(st).test(trigger) {
        return;
    }

    let shared = s.shared();
    let random_bits = random_func::random() as u16;
    let process_tile = |cur_tile: TileIndex| {
        let ss = get_road_stop_spec(cur_tile);
        if !ss.is_null() && read_field!(ss, animation.triggers).test(trigger) {
            let mut var18_extra: u8 = 0;
            if is_valid_cargo_type(cargo_type) {
                // SAFETY: A spec with Action 3 sprites has its live file.
                let grffile = unsafe { GRFFileRef::of(shared, (*ss).grf_prop.grffile.cast()) };
                var18_extra |= (u32::from(grffile.cargo_map(cargo_type)) << 8) as u8;
            }
            RoadStopAnimationBase::change_animation_frame(
                CallbackID::CBID_STATION_ANIMATION_TRIGGER,
                ss,
                st,
                cur_tile,
                (u32::from(random_bits) << 16)
                    | crate::bitmath_func::gb(random_func::random(), 0, 16),
                u32::from(trigger.to_underlying()) | u32::from(var18_extra),
                0,
            );
        }
    };

    if trigger == StationAnimationTrigger::NewCargo
        || trigger == StationAnimationTrigger::CargoTaken
        || trigger == StationAnimationTrigger::AcceptanceTick
    {
        for i in 0..custom_roadstop_tile_data(st).size() {
            process_tile(custom_roadstop_tile_data(st).get(i).tile);
        }
    } else {
        process_tile(trigger_tile);
    }
}

/// `TriggerRoadStopRandomisation`: trigger road stop randomisation. `st` is the station being
/// triggered, `tile` the exact tile of the station that should be triggered, `trigger` the
/// trigger type and `cargo_type` the cargo type causing the trigger.
#[allow(
    clippy::cast_possible_truncation,
    reason = "random_bits &= ~reseed and st->random_bits &= ~whole_reseed keep the original's implicit narrowing"
)]
#[expect(
    unsafe_code,
    reason = "field reads of a live spec, under the module's contract"
)]
pub(crate) fn trigger_road_stop_randomisation(
    st: *mut BaseStation,
    tile: TileIndex,
    trigger: StationRandomTrigger,
    cargo_type: CargoType,
) {
    native_assert!(!st.is_null());

    let s = services();

    /* Check the cached cargo trigger bitmask to see if we need
     * to bother with any further processing.
     * Note: cached_roadstop_cargo_triggers must be non-zero even for cargo-independent triggers. */
    // `st->cached_roadstop_cargo_triggers`, read once for both tests: nothing between them
    // writes it.
    let cached_roadstop_cargo_triggers = base_station_base::cached_roadstop_cargo_triggers(st);
    if cached_roadstop_cargo_triggers == CargoTypes::from_base(0) {
        return;
    }
    if is_valid_cargo_type(cargo_type) && !cached_roadstop_cargo_triggers.has_bit(cargo_type) {
        return;
    }

    let shared = s.shared();
    let mut waiting_random_triggers = base_station_base::waiting_random_triggers(st);
    waiting_random_triggers.set(trigger);
    base_station_base::set_waiting_random_triggers(st, waiting_random_triggers);

    let mut whole_reseed: u32 = 0;

    /* Bitmask of completely empty cargo types to be matched. */
    let mut empty_mask = CargoTypes::from_base(0);
    if trigger == StationRandomTrigger::CargoTaken {
        empty_mask = crate::newgrf_station::get_empty_mask(st);
    }

    let mut used_random_triggers = StationRandomTriggers::EMPTY;
    let mut process_tile = |cur_tile: TileIndex| {
        let ss = get_road_stop_spec(cur_tile);
        if ss.is_null() {
            return;
        }

        /* Cargo taken "will only be triggered if all of those
         * cargo types have no more cargo waiting." */
        if trigger == StationRandomTrigger::CargoTaken
            && (read_field!(ss, cargo_triggers) & !empty_mask) != CargoTypes::from_base(0)
        {
            return;
        }

        if !is_valid_cargo_type(cargo_type) || read_field!(ss, cargo_triggers).has_bit(cargo_type) {
            let world = World::new(shared);
            let mut object = RoadStopResolverObject::new(
                RoadStopScopeResolver::new(
                    st,
                    ss,
                    cur_tile,
                    RoadType::INVALID_ROADTYPE,
                    world.asserted(move |m| crate::station_map::get_station_type(m, cur_tile)),
                    world.get_station_gfx(cur_tile).base(),
                ),
                CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            object.set_waiting_random_triggers(base_station_base::waiting_random_triggers(st));

            object.resolve_rerandomisation();

            used_random_triggers = used_random_triggers.with(object.get_used_random_triggers());

            let mut reseed = object.get_reseed_sum();
            if reseed != 0 {
                whole_reseed |= reseed;
                reseed >>= 16;

                /* Set individual tile random bits */
                let mut random_bits = base_station_base::get_road_stop_random_bits(st, cur_tile);
                random_bits &= !reseed as u8;
                random_bits |= (random_func::random() & reseed) as u8;
                base_station_base::set_road_stop_random_bits(st, cur_tile, random_bits);

                mark_tile_dirty_by_tile(shared, cur_tile);
            }
        }
    };
    if trigger == StationRandomTrigger::NewCargo || trigger == StationRandomTrigger::CargoTaken {
        for i in 0..custom_roadstop_tile_data(st).size() {
            process_tile(custom_roadstop_tile_data(st).get(i).tile);
        }
    } else {
        process_tile(tile);
    }

    /* Update whole station random bits */
    let mut waiting_random_triggers = base_station_base::waiting_random_triggers(st);
    waiting_random_triggers.reset(used_random_triggers);
    base_station_base::set_waiting_random_triggers(st, waiting_random_triggers);
    if (whole_reseed & 0xFFFF) != 0 {
        base_station_base::set_random_bits(
            st,
            base_station_base::random_bits(st) & !whole_reseed as u16,
        );
        let random = random_func::random() & whole_reseed;
        base_station_base::set_random_bits(st, base_station_base::random_bits(st) | random as u16);
    }
}

/// [`trigger_road_stop_randomisation`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_randomise(
    st: *mut BaseStation,
    tile: u32,
    trigger: u8,
    cargo_type: u8,
) {
    trigger_road_stop_randomisation(
        st,
        TileIndex::from_base(tile),
        StationRandomTrigger::from_underlying(trigger),
        CargoType::from_base(cargo_type),
    );
}

/// `GetRoadStopSpec`: the road stop spec of the tile `t`, or null where it has none.
pub(crate) fn get_road_stop_spec(t: TileIndex) -> *const RoadStopSpec {
    let world = &World::new(services().shared());
    road_stop_spec_of(world, t, || BaseStation::get_by_tile(world, t))
}

/// [`get_road_stop_spec`] over an entry's `World`, with the station of the tile, which the original
/// looks up only for a custom spec.
pub(crate) fn road_stop_spec_of(
    world: &World<'_>,
    t: TileIndex,
    station: impl FnOnce() -> *mut BaseStation,
) -> *const RoadStopSpec {
    if !world.is_custom_road_stop_spec_index(t) {
        return ptr::null();
    }

    let st = station();
    let specindex = world.get_custom_road_stop_spec_index(t) as usize;
    if specindex < roadstop_speclist(st).size() {
        roadstop_speclist(st).get(specindex).spec
    } else {
        ptr::null()
    }
}

/// [`get_road_stop_spec`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_spec(t: u32) -> *const RoadStopSpec {
    get_road_stop_spec(TileIndex::from_base(t))
}

/// `AllocateSpecToRoadStop`: allocate a `RoadStopSpec` to a station. This is called once per
/// build operation. `spec` is the spec to allocate and `st` the station to allocate it to.
/// Returns the index within the station's road stop spec list, or `None` if the allocation
/// failed.
#[allow(
    clippy::cast_possible_truncation,
    reason = "return i converts the original's uint to the std::optional<uint8_t>"
)]
pub(crate) fn allocate_spec_to_road_stop(
    spec: *const RoadStopSpec,
    st: *mut BaseStation,
) -> Option<u8> {
    let mut i: u32;

    if spec.is_null() {
        return Some(0);
    }

    /* If station doesn't exist yet then the first slot is available. */
    if st.is_null() {
        return Some(1);
    }

    /* Try to find the same spec and return that one */
    i = 1;
    while (i as usize) < roadstop_speclist(st).size() && i < NUM_ROADSTOPSPECS_PER_STATION {
        if roadstop_speclist(st).get(i as usize).spec == spec {
            return Some(i as u8);
        }
        i += 1;
    }

    /* Try to find an unused spec slot */
    i = 1;
    while (i as usize) < roadstop_speclist(st).size() && i < NUM_ROADSTOPSPECS_PER_STATION {
        if roadstop_speclist(st).get(i as usize).spec.is_null()
            && roadstop_speclist(st).get(i as usize).grfid == 0
        {
            break;
        }
        i += 1;
    }

    if i == NUM_ROADSTOPSPECS_PER_STATION {
        /* Full, give up */
        return None;
    }

    Some(i as u8)
}

/// `AssignSpecToRoadStop`: assign a previously allocated `RoadStopSpec` specindex to a
/// station. `spec` is the spec to assign, `st` the station to allocate it to and `specindex`
/// the spec index of the allocation.
#[expect(
    unsafe_code,
    reason = "field reads of a live spec, under the module's contract"
)]
pub(crate) fn assign_spec_to_road_stop(
    spec: *const RoadStopSpec,
    st: *mut BaseStation,
    specindex: u8,
) {
    if specindex == 0 {
        return;
    }
    if usize::from(specindex) >= roadstop_speclist(st).size() {
        roadstop_speclist(st).resize(usize::from(specindex) + 1, SpecMapping::NONE);
    }

    roadstop_speclist(st).set(
        usize::from(specindex),
        SpecMapping {
            spec,
            grfid: read_field!(spec, grf_prop.grfid),
            localidx: read_field!(spec, grf_prop.local_id),
        },
    );

    road_stop_update_cached_triggers(st);
}

/// [`assign_spec_to_road_stop`], for the C++ facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_assign(
    spec: *const RoadStopSpec,
    st: *mut BaseStation,
    specindex: u8,
) {
    assign_spec_to_road_stop(spec, st, specindex);
}

/// `DeallocateSpecFromRoadStop`: deallocate a `RoadStopSpec` from a station. Called when
/// removing a single roadstop tile. `st` is the station to work with and `specindex` the index
/// of the custom roadstop within the station's roadstop spec list.
pub(crate) fn deallocate_spec_from_road_stop(st: *mut BaseStation, specindex: u8) {
    /* specindex of 0 (default) is never freeable */
    if specindex == 0 {
        return;
    }

    let s = services();
    let shared = s.shared();

    /* Check custom road stop tiles if the specindex is still in use */
    let world = World::new(shared);
    for i in 0..custom_roadstop_tile_data(st).size() {
        let tile = custom_roadstop_tile_data(st).get(i).tile;
        if world.get_custom_road_stop_spec_index(tile) == u32::from(specindex) {
            return;
        }
    }

    /* This specindex is no longer in use, so deallocate it */
    roadstop_speclist(st).set(usize::from(specindex), SpecMapping::NONE);

    /* If this was the highest spec index, reallocate */
    if usize::from(specindex) == roadstop_speclist(st).size().wrapping_sub(1) {
        let mut num_specs = roadstop_speclist(st).size().wrapping_sub(1);
        while num_specs > 0 {
            if roadstop_speclist(st).get(num_specs).grfid != 0 {
                break;
            }
            num_specs -= 1;
        }

        if num_specs > 0 {
            roadstop_speclist(st).resize(num_specs + 1, SpecMapping::NONE);
        } else {
            roadstop_speclist(st).clear();
            base_station_base::set_cached_roadstop_anim_triggers(
                st,
                StationAnimationTriggers::EMPTY,
            );
            base_station_base::set_cached_roadstop_cargo_triggers(st, CargoTypes::from_base(0));
            return;
        }
    }

    road_stop_update_cached_triggers(st);
}

/// `RoadStopUpdateCachedTriggers`: update the cached animation trigger bitmask for the station
/// `st`.
#[expect(
    unsafe_code,
    reason = "field reads of a live spec, under the module's contract"
)]
pub(crate) fn road_stop_update_cached_triggers(st: *mut BaseStation) {
    base_station_base::set_cached_roadstop_anim_triggers(st, StationAnimationTriggers::EMPTY);
    base_station_base::set_cached_roadstop_cargo_triggers(st, CargoTypes::from_base(0));

    /* Combine animation trigger bitmask for all road stop specs
     * of this station. */
    for i in 0..roadstop_speclist(st).size() {
        let spec = roadstop_speclist(st).get(i).spec;
        if spec.is_null() {
            continue;
        }
        base_station_base::set_cached_roadstop_anim_triggers(
            st,
            base_station_base::cached_roadstop_anim_triggers(st)
                .with(read_field!(spec, animation.triggers)),
        );
        base_station_base::set_cached_roadstop_cargo_triggers(
            st,
            base_station_base::cached_roadstop_cargo_triggers(st)
                | read_field!(spec, cargo_triggers),
        );
    }
}

/// [`road_stop_update_cached_triggers`], for the station consoles.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_cache(st: *mut BaseStation) {
    road_stop_update_cached_triggers(st);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRoadStopResolverServices" ["roadstop_resolver"] => Services {
        existing_town,
        make_town,
        shared,
    };
}

/// The maximum amount of roadstops a single GRF is allowed to add
pub(crate) const NUM_ROADSTOPS_PER_GRF: u32 = u16::MAX as u32 - 1;

/// `RoadStopClassID`, retaining every original uint16 value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopClassID(u16);
crate::enum_type::impl_underlying!(RoadStopClassID, u16);
impl RoadStopClassID {
    /// The lowest valid value
    pub const ROADSTOP_CLASS_BEGIN: Self = Self(0);
    /// Default road stop class.
    pub const ROADSTOP_CLASS_DFLT: Self = Self(0);
    /// Waypoint class.
    pub const ROADSTOP_CLASS_WAYP: Self = Self(1);
    /// Maximum number of classes.
    pub const ROADSTOP_CLASS_MAX: Self = Self(u16::MAX);
}
/// The label of the default road stop class.
pub const ROADSTOP_CLASS_LABEL_DEFAULT: u32 = u32::from_be_bytes(*b"DFLT");
/// The label of the waypoint road stop class.
pub const ROADSTOP_CLASS_LABEL_WAYPOINT: u32 = u32::from_be_bytes(*b"WAYP");

/// `RoadStopClass`: the class registry of the road stop specs.
pub(crate) type RoadStopClass = crate::newgrf_class::NewGRFClass<RoadStopSpec>;

static ROADSTOP_REGISTRY: GameState<Registry<RoadStopSpec>> = GameState::new(Registry::new());
impl ClassSpec for RoadStopSpec {
    type Index = RoadStopClassID;
    fn registry() -> *mut Registry<Self> {
        ROADSTOP_REGISTRY.get()
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn class_index(spec: *const Self) -> RoadStopClassID {
        // SAFETY: The caller's contract.
        unsafe { (*spec).class_index }
    }
    fn index(spec: *const Self) -> u16 {
        crate::raw_field::record_accessors! {
            spec: RoadStopSpec => spec;
            /// `index`.
            @private get index: u16;
        }
        index(spec)
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn set_index(spec: *mut Self, index: u16) {
        // SAFETY: The caller's contract.
        unsafe { (*spec).index = index };
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn local_id(spec: *const Self) -> u16 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.local_id }
    }
    #[expect(unsafe_code, reason = "a field access of a live spec")]
    fn grfid(spec: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        unsafe { (*spec).grf_prop.grfid }
    }
    /// `RoadStopClass::IsUIAvailable`.
    fn is_ui_available(_class: ClassRef<Self>, _index: u32) -> bool {
        true
    }
    /// `RoadStopClass::InsertDefaults`.
    #[allow(unsafe_code, reason = "inserts the original's null default specs")]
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

/// `RoadStopAvailabilityType`: various different options for availability, restricting the
/// roadstop to be only for busses or for trucks.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopAvailabilityType(u8);
crate::enum_type::impl_underlying!(RoadStopAvailabilityType, u8);
impl RoadStopAvailabilityType {
    /// This `RoadStop` is for passenger (bus) stops.
    pub const ROADSTOPTYPE_PASSENGER: Self = Self(0);
    /// This `RoadStop` is for freight (truck) stops.
    pub const ROADSTOPTYPE_FREIGHT: Self = Self(1);
    /// This `RoadStop` is for both types of station road stops.
    pub const ROADSTOPTYPE_ALL: Self = Self(2);
    /// The end of the availability types.
    pub const ROADSTOPTYPE_END: Self = Self(3);
}

/// `RoadStopDrawMode`: different draw modes to disallow rendering of some parts of the stop or
/// road.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopDrawMode(u8);
impl RoadStopDrawMode {
    /// Bay stops: Draw the road itself
    pub const Road: Self = Self(0);
    /// Drive-through stops: Draw the road overlay, e.g. pavement
    pub const Overlay: Self = Self(1);
    /// Waypoints: Draw the sprite layout ground tile (on top of the road)
    pub const WaypGround: Self = Self(2);
}
/// `RoadStopDrawModes`, `EnumBitSet<RoadStopDrawMode, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopDrawModes(u8);
crate::strong_typedef_type::impl_base!(RoadStopDrawModes, u8);
crate::base_bitset_type::impl_enum_bitset!(RoadStopDrawModes, RoadStopDrawMode, u8; test);
impl crate::base_bitset_type::BaseBitSet for RoadStopDrawModes {
    type Element = RoadStopDrawMode;
    fn test(self, value: RoadStopDrawMode) -> bool {
        Self::test(self, value)
    }
}

/// `RoadStopSpecFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopSpecFlag(u8);
impl RoadStopSpecFlag {
    /// Callback 141 needs random bits.
    pub const Cb141RandomBits: Self = Self(0);
    /// Do not show catenary.
    pub const NoCatenary: Self = Self(2);
    /// Stop is drive-through only.
    pub const DriveThroughOnly: Self = Self(3);
    /// No auto road connection.
    pub const NoAutoRoadConnection: Self = Self(4);
    /// Only show in the road build menu (not tram).
    pub const RoadOnly: Self = Self(5);
    /// Only show in the tram build menu (not road).
    pub const TramOnly: Self = Self(6);
    /// Read draw mode from register 0x100.
    pub const DrawModeRegister: Self = Self(8);
}
/// `RoadStopSpecFlags`, `EnumBitSet<RoadStopSpecFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopSpecFlags(u8);
crate::strong_typedef_type::impl_base!(RoadStopSpecFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(RoadStopSpecFlags, RoadStopSpecFlag, u8; test);
impl crate::base_bitset_type::BaseBitSet for RoadStopSpecFlags {
    type Element = RoadStopSpecFlag;
    fn test(self, value: RoadStopSpecFlag) -> bool {
        Self::test(self, value)
    }
}

/// A live road stop spec, read in place. It is valid until the next reset of the specs, which only
/// the loading of `NewGRF`s brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopSpecRef(ptr::NonNull<RoadStopSpec>);

impl RoadStopSpecRef {
    /// `RoadStopClass::Get(cls)->GetSpec(id)`, which is none past the specs of the class and for the
    /// type of the original game.
    #[must_use]
    pub fn in_class(cls: RoadStopClassID, id: u32) -> Option<Self> {
        Self::from_ptr(RoadStopClass::get(cls).get_spec(id))
    }

    /// [`Self::in_class`], with the numbers of a picker.
    #[must_use]
    pub fn of_class(cls_id: i32, id: i32) -> Option<Self> {
        Self::in_class(road_stop_class_index(cls_id), id.cast_unsigned())
    }

    /// The spec at an address, unless that is null.
    pub(crate) const fn from_ptr(spec: *const RoadStopSpec) -> Option<Self> {
        match ptr::NonNull::new(spec.cast_mut()) {
            Some(spec) => Some(Self(spec)),
            None => None,
        }
    }

    /// The address of the spec.
    pub(crate) const fn as_ptr(self) -> *const RoadStopSpec {
        self.0.as_ptr()
    }

    crate::raw_field::record_accessors! {
        self => self.as_ptr();
        /// Name of this stop.
        @public get name: StringID;
        /// The kinds of stop this spec may build.
        @public get stop_type: RoadStopAvailabilityType;
        /// The flags.
        @public get flags: RoadStopSpecFlags;
    }

    /// Class index of this spec.
    #[must_use]
    pub fn class_index(self) -> RoadStopClassID {
        RoadStopSpec::class_index(self.as_ptr())
    }

    /// Index within class of this spec.
    #[must_use]
    pub fn index(self) -> u16 {
        RoadStopSpec::index(self.as_ptr())
    }

    /// `spec->badges`.
    #[expect(unsafe_code, reason = "borrows the live vector for its view")]
    #[must_use]
    pub fn badges(self) -> BadgeSpan {
        // SAFETY: The specs keep their addresses and badges until the next loading; the borrow
        // covers the vector alone and ends with the view's construction.
        unsafe { (*self.as_ptr()).badges.badge_view() }
    }

    /// Whether the spec is for this kind of road: neither for the other one alone.
    fn is_for_road_type(self, roadtype: RoadType) -> bool {
        let flags = self.flags();
        (!flags.test(RoadStopSpecFlag::RoadOnly) || road_type_is_road(roadtype))
            && (!flags.test(RoadStopSpecFlag::TramOnly) || road_type_is_tram(roadtype))
    }
}

/// Whether a spec of this availability is for buses or lorries.
#[must_use]
pub fn is_for_stop_type(stop_type: RoadStopAvailabilityType, rs: RoadStopType) -> bool {
    stop_type == RoadStopAvailabilityType::ROADSTOPTYPE_ALL
        || stop_type
            == if rs == RoadStopType::Bus {
                RoadStopAvailabilityType::ROADSTOPTYPE_PASSENGER
            } else {
                RoadStopAvailabilityType::ROADSTOPTYPE_FREIGHT
            }
}

/// `GetIfStopIsForType`: checks if the given `RoadStopSpec` is compatible with the given
/// `RoadStopType` and `RoadType`.
fn get_if_stop_is_for_type(
    roadstopspec: Option<RoadStopSpecRef>,
    rs: RoadStopType,
    roadtype: RoadType,
) -> bool {
    /* The roadstopspec is nullptr, must be the default station, always return true. */
    let Some(roadstopspec) = roadstopspec else {
        return true;
    };

    if !roadstopspec.is_for_road_type(roadtype) {
        return false;
    }

    let stop_type = roadstopspec.stop_type();
    if stop_type == RoadStopAvailabilityType::ROADSTOPTYPE_ALL {
        return true;
    }

    match rs {
        RoadStopType::Bus => stop_type == RoadStopAvailabilityType::ROADSTOPTYPE_PASSENGER,
        RoadStopType::Truck => stop_type == RoadStopAvailabilityType::ROADSTOPTYPE_FREIGHT,
        _ => not_reached(),
    }
}

/// A class of road stops, resolved once. It is valid until the next reset of the classes, which only
/// the loading of `NewGRF`s brings.
#[derive(Clone, Copy)]
pub struct RoadStopClassRef(ClassRef<RoadStopSpec>);

impl std::fmt::Debug for RoadStopClassRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("RoadStopClassRef")
            .field(&self.0.index())
            .finish()
    }
}

impl RoadStopClassRef {
    /// `RoadStopClass::Get(cls)`.
    #[must_use]
    pub fn get(cls: RoadStopClassID) -> Self {
        Self(RoadStopClass::get(cls))
    }

    /// `PickerCallbacksNewGRFClass<RoadStopClass>::GetClass(cls_id)`.
    #[must_use]
    pub fn of(cls_id: i32) -> Self {
        Self::get(road_stop_class_index(cls_id))
    }

    /// `name`.
    #[must_use]
    pub fn name(self) -> StringID {
        self.0.name()
    }

    /// `IsWaypointClass`, of a class of road stops.
    #[must_use]
    pub fn is_for_waypoints(self) -> bool {
        is_waypoint_class(self.0.global_id())
    }

    /// `Specs()`, of which that of the original game is none.
    #[expect(unsafe_code, reason = "loads one element of the class's specs")]
    pub fn specs(self) -> impl Iterator<Item = Option<RoadStopSpecRef>> {
        let (specs, count) = self.0.specs();
        // SAFETY: The class module's contract: the span is live until specs are assigned.
        (0..count).map(move |index| RoadStopSpecRef::from_ptr(unsafe { specs.add(index).read() }))
    }

    /// `GetIfClassHasNewStopsByType`: checks if the class has any specs assigned to it, compatible
    /// with the given `RoadStopType` and `RoadType`.
    #[must_use]
    pub fn has_new_stops_by_type(self, rs: RoadStopType, roadtype: RoadType) -> bool {
        self.specs()
            .any(|spec| get_if_stop_is_for_type(spec, rs, roadtype))
    }
}

/// `PickerCallbacksNewGRFClass<RoadStopClass>::GetClassIndex(cls_id)`.
#[must_use]
pub fn road_stop_class_index(cls_id: i32) -> RoadStopClassID {
    class_index_of::<RoadStopSpec>(cls_id)
}

/// `IsRoadStopEverAvailable`, for a road type: whether a station of this type can have the stop.
#[must_use]
pub fn is_road_stop_ever_available(
    spec: Option<RoadStopSpecRef>,
    r#type: StationType,
    roadtype: RoadType,
) -> bool {
    let Some(spec) = spec else {
        return true;
    };
    if !spec.is_for_road_type(roadtype) {
        return false;
    }

    match spec.stop_type() {
        RoadStopAvailabilityType::ROADSTOPTYPE_ALL => true,
        RoadStopAvailabilityType::ROADSTOPTYPE_PASSENGER => r#type == StationType::Bus,
        RoadStopAvailabilityType::ROADSTOPTYPE_FREIGHT => r#type == StationType::Truck,
        _ => not_reached(),
    }
}

/// `IsRoadStopAvailable`, for a road type: check whether a road stop type can be built. Returns true
/// if building is allowed.
#[expect(unsafe_code, reason = "names the live file of the spec")]
#[must_use]
pub fn is_road_stop_available(
    spec: Option<RoadStopSpecRef>,
    r#type: StationType,
    roadtype: RoadType,
) -> bool {
    if !is_road_stop_ever_available(spec, r#type, roadtype) {
        return false;
    }
    let Some(spec) = spec.filter(|spec| {
        RoadStopAnimationBase::callback_mask(spec.as_ptr()).test(RoadStopCallbackMask::Avail)
    }) else {
        return true;
    };

    let callback = CallbackID::CBID_STATION_AVAILABILITY;
    let args = RoadStopCallbackArgs {
        callback,
        param1: 0,
        param2: 0,
        roadstopspec: spec.as_ptr(),
        st: ptr::null_mut(),
        tile: TileIndex::INVALID_TILE,
        roadtype,
        r#type,
        view: 0,
    };
    let cb_res = get_road_stop_callback(&args, RegisterSpan::EMPTY);
    if cb_res == CALLBACK_FAILED {
        return true;
    }

    // SAFETY: The file of a spec lives until the specs are reset.
    let grffile =
        unsafe { GRFFileRef::of(shared(), RoadStopAnimationBase::grffile(spec.as_ptr())) };
    convert_8bit_boolean_callback(grffile, callback, cb_res)
}

impl RoadStopSpec {
    /// `RoadStopSpec{}`: the member initialisers of `newgrf_roadstop.h`, and everything else
    /// zero or empty. `class_index` and `index` are unset in the original until property 08 and
    /// `Insert` write them; nothing reads them before.
    pub const DEFAULT: Self = Self {
        class_index: RoadStopClassID::ROADSTOP_CLASS_BEGIN,
        index: 0,
        grf_prop: GrfProps {
            local_id: 0,
            grfid: 0,
            grffile: ptr::null(),
            spritegroups: NativeVec::new(),
        },
        name: StringID::from_base(0),
        stop_type: RoadStopAvailabilityType::ROADSTOPTYPE_ALL,
        draw_mode: RoadStopDrawModes(crate::base_bitset_type::set_u8(
            crate::base_bitset_type::set_u8(0, RoadStopDrawMode::Road.0),
            RoadStopDrawMode::Overlay.0,
        )),
        callback_mask: RoadStopCallbackMasks::EMPTY,
        flags: RoadStopSpecFlags(0),
        cargo_triggers: CargoTypes::from_base(0),
        animation: StationAnimationInfo::DEFAULT,
        build_cost_multiplier: 16,
        clear_cost_multiplier: 16,
        bridgeable_info: [BridgeableTileInfo::DEFAULT; 6],
        badges: NativeVec::new(),
    };
}

/// `RoadStopView`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopView(u8);
impl RoadStopView {
    /// Bay road stop, facing Northeast
    pub const RSV_BAY_NE: Self = Self(0);
    /// Bay road stop, facing Southeast
    pub const RSV_BAY_SE: Self = Self(1);
    /// Bay road stop, facing Southwest
    pub const RSV_BAY_SW: Self = Self(2);
    /// Bay road stop, facing Northwest
    pub const RSV_BAY_NW: Self = Self(3);
    /// Drive through road stop, X axis
    pub const RSV_DRIVE_THROUGH_X: Self = Self(4);
    /// Drive through road stop, Y axis
    pub const RSV_DRIVE_THROUGH_Y: Self = Self(5);

    /// The view as the number that a sprite layout is given.
    #[must_use]
    pub const fn to_underlying(self) -> u8 {
        self.0
    }
}

/// `RoadStopSpec::GetBuildCost`: get the cost for building a road stop of this type.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) fn get_build_cost(
    spec: *const RoadStopSpec,
    category: crate::economy_type::Price,
) -> i64 {
    let shared = services().shared();
    crate::economy_func::get_price(
        shared,
        category,
        u32::from(read_field!(spec, build_cost_multiplier)),
        // SAFETY: A spec's file is live while the spec is.
        unsafe { GRFFileRef::new(shared, (*spec).grf_prop.grffile.cast()) },
        -4,
    )
}

/// `RoadStopSpec::GetClearCost`: get the cost for clearing a road stop of this type.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) fn get_clear_cost(
    spec: *const RoadStopSpec,
    category: crate::economy_type::Price,
) -> i64 {
    let shared = services().shared();
    crate::economy_func::get_price(
        shared,
        category,
        u32::from(read_field!(spec, clear_cost_multiplier)),
        // SAFETY: A spec's file is live while the spec is.
        unsafe { GRFFileRef::new(shared, (*spec).grf_prop.grffile.cast()) },
        -4,
    )
}

#[cfg(test)]
mod evidence_tests;
#[cfg(test)]
mod tests {
    use super::*;

    /// `RoadStopSpec{}` holds the member initialisers of `newgrf_roadstop.h`: `stop_type`
    /// `ROADSTOPTYPE_ALL`, `draw_mode` `{Road, Overlay}`, both cost multipliers 16, every
    /// `bridgeable_info` entry `BridgeableTileInfo{}` (`{0, BRIDGEPILLARFLAGS_ALL}`), and
    /// `animation` at `AnimationInfo`'s defaults; property 08 alone leaves them so.
    #[test]
    fn the_default_spec_holds_the_original_member_initialisers() {
        let spec = RoadStopSpec::DEFAULT;
        assert_eq!(spec.stop_type, RoadStopAvailabilityType::ROADSTOPTYPE_ALL);
        assert!(spec.draw_mode.test(RoadStopDrawMode::Road));
        assert!(spec.draw_mode.test(RoadStopDrawMode::Overlay));
        assert!(!spec.draw_mode.test(RoadStopDrawMode::WaypGround));
        assert_eq!(spec.draw_mode.base(), 0b11);
        assert_eq!(spec.build_cost_multiplier, 16);
        assert_eq!(spec.clear_cost_multiplier, 16);
        for info in spec.bridgeable_info {
            assert_eq!(info.height, 0);
            assert_eq!(info.disallowed_pillars.base(), 0xFF);
        }
        assert_eq!(spec.animation.frames, 0);
        assert_eq!(
            spec.animation.status,
            crate::newgrf_animation_type::AnimationStatus::NoAnimation
        );
        assert_eq!(spec.animation.speed, 2);
        assert_eq!(spec.animation.triggers, StationAnimationTriggers::EMPTY);
        assert_eq!(spec.callback_mask, RoadStopCallbackMasks::EMPTY);
        assert_eq!(spec.flags.base(), 0);
        assert_eq!(spec.cargo_triggers, CargoTypes::from_base(0));
        assert!(spec.badges.is_empty());
        assert!(spec.grf_prop.grffile.is_null());
    }

    /// `assert(st != nullptr)` is `TriggerRoadStopRandomisation`'s first statement.
    #[test]
    fn trigger_road_stop_randomisation_with_a_null_station_ends_at_the_native_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        trigger_road_stop_randomisation(
            ptr::null_mut(),
            TileIndex::from_base(5),
            StationRandomTrigger::NewCargo,
            CargoType::from_base(0),
        );
    }

    /// `assert(st != nullptr)` is `TriggerRoadStopAnimation`'s first statement.
    #[test]
    fn trigger_road_stop_animation_with_a_null_station_ends_at_the_native_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        trigger_road_stop_animation(
            ptr::null_mut(),
            TileIndex::from_base(5),
            StationAnimationTrigger::NewCargo,
            CargoType::from_base(0),
        );
    }
}
