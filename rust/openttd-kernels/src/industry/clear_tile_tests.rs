/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ClearTile_Industry` through the whole of `~Industry` of an industry with one tile.
//!
//! The fixture's tables are leaked once a thread, and the production pools hold only the test's
//! industry, under `town::tests::GLOBAL_LOCK`.

use super::{
    GenerationServices, INDUSTRY_POOL, IndustryCost, IndustryCostServices, LifecycleServices,
    Services, record, resolver, tile,
};
use crate::clear_map::ClearGround;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::industry_type::{IndustryID, IndustryType};
use crate::news_func::testing::{Effect, take};
use crate::script_event_types::ScriptEvent;
use crate::test_kit::leak;
use crate::test_tables::{const_default0, unreachable0, unreachable1, unreachable2, unreachable3};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::window_func::testing as windows;
use std::cell::RefCell;
use std::ptr;

/// The tile of the industry.
const TILE: TileIndex = TileIndex::from_base(0x500);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The news and script effects before each window call and before the tile is cleared, and
    /// the pool's items then.
    static STEPS: RefCell<Vec<(Vec<Effect>, usize)>> = const { RefCell::new(Vec::new()) };
    static REGIONS: RefCell<crate::water_regions::Regions> =
        RefCell::new(crate::water_regions::Regions::new(64, 64));
    static WATER: &'static crate::water::WaterServices = leak(crate::water::WaterServices {
        aircraft: ptr::null(),
        clear: ptr::null(),
        commands: ptr::null(),
        company: ptr::null(),
        cost: ptr::null(),
        rail: ptr::null(),
        rail_commands: ptr::null(),
        road: ptr::null(),
        set_tree_ground: unreachable3,
        signal_context: unreachable0,
        train: ptr::null(),
        vehicles: ptr::null(),
        water_regions,
    });
    static STATIONS: &'static crate::station_cmd::CommandServicesTable =
        leak(crate::station_cmd::CommandServicesTable {
            vehicle: leak(crate::vehicle::VehicleServices {
                newgrf: vehicle_resolver,
                ..crate::test_tables::VEHICLE
            }),
            ..crate::test_tables::STATION_COMMANDS
        });
    static CATCHMENT: &'static crate::station::CatchmentServices =
        leak(crate::station::CatchmentServices {
            // The map alone, which the test installs.
            shared: leak(crate::services::Services {
                map: crate::map_func::fixture::statics(),
                ..crate::test_tables::SHARED
            }),
            ..crate::test_tables::CATCHMENT
        });
    static SUBSIDIES: &'static crate::subsidy::Services = leak(crate::test_tables::SUBSIDY);
}
fn step() {
    STEPS.with_borrow_mut(|steps| steps.push((take(), INDUSTRY_POOL.num_items())));
}
/// `DoClearSquare`'s `MarkTileDirtyByTile` of the tile, which has no water to keep: it follows
/// `MakeClear` at once.
extern "C" fn mark_dirty(tile: u32) {
    assert_eq!(tile, TILE.base());
    let shared = CATCHMENT.with(|t| t.shared);
    assert!(is_clear_grass(shared, TILE));
    step();
}
/// Whether the tile of `shared`'s map is clear grass.
#[expect(unsafe_code, reason = "the fixture's leaked shared table")]
fn is_clear_grass(shared: *const crate::services::Services, tile: TileIndex) -> bool {
    // SAFETY: The fixture leaked the table.
    let map = crate::map_func::World::new(unsafe { &*shared });
    map.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(&map, tile).is_clear_ground(ClearGround::CLEAR_GRASS)
}
extern "C" fn water_regions() -> *mut crate::water_regions::Regions {
    REGIONS.with(RefCell::as_ptr)
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    WATER.with(|t| ptr::from_ref(*t))
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATIONS.with(|t| ptr::from_ref(*t))
}
extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.with(|t| ptr::from_ref(*t))
}
extern "C" fn subsidies() -> *const crate::subsidy::Services {
    SUBSIDIES.with(|t| ptr::from_ref(*t))
}
extern "C" fn vehicle_resolver() -> *const crate::newgrf_vehicle::Services {
    &crate::newgrf_vehicle::TEST_TABLE
}
extern "C" fn no_vehicle(_: u32) -> Option<crate::vehicle::VehicleRef> {
    None
}
extern "C" fn expense(_: *mut IndustryCost, _: u8, _: i64) {}
extern "C" fn yes() -> bool {
    true
}

/// The industry tables, over `shared`, that a deletion reads.
fn industries(shared: &crate::services::Services) -> &'static crate::animated_tile::Services {
    leak(crate::animated_tile::Services {
        shared,
        industries: leak(Services {
            shared,
            resolver: leak(resolver::ResolverServices {
                lifecycle: leak(LifecycleServices {
                    restoration: leak(crate::water::RestorationServices {
                        make_river: unreachable2,
                    }),
                    subsidies,
                    ..crate::test_tables::INDUSTRY_LIFECYCLE
                }),
                ..crate::test_tables::INDUSTRY_RESOLVER
            }),
            ..Services::TEST_TABLE
        }),
        ..crate::test_tables::ANIMATION
    })
}

/// `ClearTile_Industry(tile, DoCommandFlag::Execute)` in the editor.
#[expect(unsafe_code, reason = "calls the body over the fixture's tables")]
fn clear_tile(shared: &crate::services::Services) {
    let tiles = tile::TileServices {
        shared,
        ..crate::test_tables::INDUSTRY_TILES
    };
    let policy = tile::TilePolicyServices {
        object_in_way: unreachable2,
        command_checks: ptr::null(),
    };
    let costs = IndustryCostServices {
        zero: unreachable1,
        error: unreachable2,
        expense_money: expense,
        success: unreachable1,
    };
    let generation = GenerationServices {
        environment: crate::services::EnvironmentServices {
            editor: yes,
            freeform_edges: unreachable0,
        },
        set_progress: unreachable3,
        increase_progress: unreachable2,
    };
    // SAFETY: The tables above outlive the call, and `expense` ignores the null result it is given.
    unsafe {
        tile::clear_tile_industry(
            ptr::null_mut(),
            TILE,
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            &raw const tiles,
            &raw const policy,
            &raw const costs,
            &raw const generation,
        );
    }
}

/// The AI close event, then the game close event, then `~Industry` with the slot still taken,
/// then `PostDestructor`'s windows with it free, as the original's order.
#[test]
fn clear_tile_industry_closes_before_destroying() {
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut map = crate::map_func::fixture::TestMap::new(6, 6).with_shared(|s| {
        s.current_company = const_default0;
        s.mark_dirty = mark_dirty;
        // The tile lies on the map's playable north-eastern edge.
        s.settings = leak(crate::settings_type::SettingAddresses {
            freeform_edges: leak(false),
            ..crate::settings_type::SettingAddresses::NULL
        });
        s.sprite_groups = crate::saveload::test_codec::test_sprite_groups;
        s.station_catchment = station_catchment;
        s.station_commands = station_commands;
        s.vehicle_next = no_vehicle;
        s.water_services = water_services;
    });
    map.set_tile_type(TILE, TileType::MP_INDUSTRY);
    map.set_m2(TILE, 12);
    // `WaterClass::Invalid`, above the owner's bits.
    map.with_world(|w| w.types.set_m1(TILE, 3 << 5))
        .expect("in-bounds test map tile");
    let previous = crate::animated_tile::exchange(industries(map.shared()));
    let pool = record::fixture::TestIndustries::new();
    pool.add_at(12, |i| {
        i.r#type = IndustryType::from_base(202);
        i.location = TileArea {
            tile: TILE,
            w: 1,
            h: 1,
        };
    });
    take();
    windows::take();
    windows::observe(Some(|_| step()));
    clear_tile(map.shared());
    windows::observe(None);
    let close = ScriptEvent::industry_close(IndustryID::from_base(12));
    assert_eq!(
        STEPS.take(),
        [
            // The tile's inspect window, the destructor's first effect.
            (
                vec![Effect::ScriptEventNew(close), Effect::ScriptEventNew(close)],
                1
            ),
            // The tile's clearing, whose redraws are `DoClearSquare`'s and then
            // `MakeWaterKeepingClass`'s.
            (vec![], 1),
            (vec![], 1),
            // The industry's news, then its three windows.
            (vec![Effect::DeleteIndustryNews(12)], 1),
            (vec![], 1),
            (vec![], 1),
            // PostDestructor.
            (vec![], 0),
            (vec![], 0),
        ]
    );
    windows::take();
    crate::animated_tile::exchange(previous);
}
