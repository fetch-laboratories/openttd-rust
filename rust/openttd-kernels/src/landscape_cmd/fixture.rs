/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The tables of the landscape, road, tunnel and water commands over a test's map, for the
//! tests that nest one command in another.
use crate::company_type::{CompanyID, Owner};
use crate::map_func::fixture::TestMap;
use crate::services::{CommandServices, Services};
use crate::settings_type::SettingAddresses;
use crate::test_kit::{FAKE_COMMAND_COSTS, TestCompanies, TestStations, leak};
use crate::test_tables as tables;
use crate::tile_type::TileIndex;
use std::cell::{Cell, RefCell};

/// The tables the shared table's getters return on this thread.
#[derive(Clone, Copy)]
struct Tables {
    landscape: &'static super::LandscapeServices,
    company: &'static crate::company::Services,
    ground: &'static crate::water::WaterServices,
    road: &'static crate::road_cmd::RoadCommandServices,
    stations: &'static crate::station_cmd::CommandServicesTable,
    types: &'static crate::type_availability::Services,
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static TABLES: Cell<Option<Tables>> = const { Cell::new(None) };
    static CURRENT: Cell<Owner> = const { Cell::new(CompanyID::from_base(0)) };
    static LOCAL: Cell<Owner> = const { Cell::new(CompanyID::from_base(0)) };
    static FREEFORM: Cell<bool> = const { Cell::new(true) };
    static MAX_TUNNEL_LENGTH: Cell<u16> = const { Cell::new(u16::MAX) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    static DIRTY: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    static REGIONS: RefCell<Option<crate::water_regions::Regions>> =
        const { RefCell::new(None) };
}
fn installed() -> Tables {
    TABLES.get().expect("the fixture's tables")
}
extern "C" fn landscape_commands() -> *const super::LandscapeServices {
    installed().landscape
}
extern "C" fn company() -> *const crate::company::Services {
    installed().company
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    installed().ground
}
extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices {
    installed().road
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    installed().stations
}
extern "C" fn type_availability() -> *const crate::type_availability::Services {
    installed().types
}
extern "C" fn not_in_editor() -> bool {
    false
}
extern "C" fn water_regions() -> *mut crate::water_regions::Regions {
    REGIONS.with_borrow_mut(|r| std::ptr::from_mut(r.as_mut().expect("the fixture's regions")))
}
extern "C" fn current_company() -> u8 {
    CURRENT.get().base()
}
extern "C" fn local_company() -> u8 {
    LOCAL.get().base()
}
/// `Random`: 1, 2 and so on.
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    DRAWS.get()
}
extern "C" fn mark_dirty(tile: u32) {
    DIRTY.with_borrow_mut(|tiles| tiles.push(tile));
}

/// A map of `2^log_x` by `2^log_y` tiles whose shared table reads this thread's values, which
/// are reset.
fn test_map(
    (log_x, log_y): (u32, u32),
    stations: &TestStations,
    configure: impl FnOnce(&mut Services),
) -> TestMap {
    static FINITE: bool = false;
    static BUILD_ON_SLOPES: bool = true;
    CURRENT.set(CompanyID::from_base(0));
    LOCAL.set(CompanyID::from_base(0));
    FREEFORM.set(true);
    REGIONS.set(Some(crate::water_regions::Regions::new(
        1 << log_x,
        1 << log_y,
    )));
    let map = TestMap::new(log_x, log_y).with_shared(|s| {
        s.current_company = current_company;
        s.local_company = local_company;
        s.company_identity = crate::test_kit::company_identity;
        s.mark_dirty = mark_dirty;
        s.random = random;
        s.road_commands = road_commands;
        s.station_commands = station_commands;
        s.station_pool = stations.slot();
        s.type_availability = type_availability;
        s.water_services = water_services;
        s.settings = leak(SettingAddresses {
            build_on_slopes: &raw const BUILD_ON_SLOPES,
            freeform_edges: FREEFORM.with(Cell::as_ptr).cast_const(),
            infinite_money: &raw const FINITE,
            max_tunnel_length: MAX_TUNNEL_LENGTH.with(Cell::as_ptr).cast_const(),
            ..SettingAddresses::NULL
        });
        configure(s);
    });
    map.with_movement()
}

/// The tables of the rail, road, water and tunnel commands over `commands`, which the shared
/// table's getters return from now on.
fn install_tables(
    commands: &'static CommandServices,
    company: &'static crate::company::Services,
) -> (
    &'static crate::tunnelbridge_cmd::TunnelBridgeServices,
    &'static crate::water_cmd::WaterCommandServices,
    &'static crate::water::WaterServices,
) {
    let (shared, cost) = (company.shared, &FAKE_COMMAND_COSTS);
    let rail = leak(crate::rail_cmd::RailCommandServices {
        shared,
        cost,
        command: commands,
        signal: std::ptr::null(),
        train: leak(tables::TRAIN_LEAVES),
        crossing_with_competitor: tables::unreachable0,
    });
    let road = leak(crate::road_cmd::RoadCommandServices {
        rail_commands: rail,
        ..crate::road_cmd::RoadCommandServices::TEST_TABLE
    });
    let ground = leak(crate::water::WaterServices {
        aircraft: std::ptr::null(),
        commands,
        company,
        cost,
        rail_commands: rail,
        road: std::ptr::null(),
        signal_context: tables::unreachable0,
        train: std::ptr::null(),
        vehicles: std::ptr::null(),
        water_regions,
    });
    let water = leak(crate::water_cmd::WaterCommandServices {
        command: commands,
        cost,
        rail,
        shared,
        water: ground,
    });
    let tunnel_bridge = leak(crate::tunnelbridge_cmd::TunnelBridgeServices {
        company,
        objects: std::ptr::null(),
        rail,
        road,
        water,
    });
    let owners = leak(crate::tile_owner::Services {
        industry: std::ptr::null(),
        objects: std::ptr::null(),
        rail,
        shared,
        station: std::ptr::null(),
        tunnel_bridge,
        water,
    });
    let landscape = leak(super::LandscapeServices {
        commands,
        costs: cost,
        shared,
        tile_procs: leak(super::TileServices {
            owners,
            ..tables::LANDSCAPE_TILES
        }),
        ..tables::LANDSCAPE
    });
    let stations = leak(crate::station_cmd::CommandServicesTable {
        shared,
        rail,
        cost,
        command: commands,
        ..tables::STATION_COMMANDS
    });
    TABLES.set(Some(Tables {
        landscape,
        company,
        ground,
        road,
        stations,
        types: &tables::TYPE_AVAILABILITY,
    }));
    (tunnel_bridge, water, ground)
}

/// Commands over a map of clear land at height 0, for companies 0 and 1, each of which may
/// clear any number of tiles and holds no money. Company 0 is current and local. The lock
/// serializes the vehicle hash, the prices and the animated tiles.
pub(crate) struct Commands {
    pub(crate) map: TestMap,
    pub(crate) companies: &'static mut TestCompanies,
    pub(crate) shared: &'static Services,
    pub(crate) command: &'static CommandServices,
    pub(crate) tunnel_bridge: &'static crate::tunnelbridge_cmd::TunnelBridgeServices,
    pub(crate) water: &'static crate::water_cmd::WaterCommandServices,
    pub(crate) ground: &'static crate::water::WaterServices,
    previous_animation: *const crate::animated_tile::Services,
    _masks: crate::test_kit::RoadTypeMasks,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Commands {
    /// The tables over a map of `2^log_x` by `2^log_y` tiles, with `stations`, and the shared
    /// table changed by `configure`.
    #[expect(unsafe_code, reason = "writes the fixture's own fresh companies")]
    pub(crate) fn new(
        size: (u32, u32),
        stations: &TestStations,
        configure: impl FnOnce(&mut Services),
    ) -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let companies = crate::test_kit::valid_companies(&[0, 1]);
        for id in [0, 1] {
            // SAFETY: The fixture's own fresh record.
            unsafe {
                (*companies.record(CompanyID::from_base(id)))
                    .finances
                    .clear_limit = u32::MAX;
            }
        }
        let map = test_map(size, stations, configure);
        let shared = leak(*map.shared());
        let finance = leak(crate::company::FinanceServices {
            pool: companies.slot(),
            invalidate_company_windows: tables::noop1,
            ..tables::FINANCE
        });
        let cost = &FAKE_COMMAND_COSTS;
        let commands = leak(CommandServices {
            shared,
            finance,
            cost,
            company,
            landscape_commands,
            infrastructure_dirty: tables::noop1,
            ..tables::COMMANDS
        });
        let company = leak(crate::company::Services {
            shared,
            finance,
            cost,
            identity: companies.identity(&tables::COMPANY_IDENTITY),
            ..tables::COMPANY
        });
        let (tunnel_bridge, water, ground) = install_tables(commands, company);
        let previous_animation =
            crate::animated_tile::exchange(leak(crate::animated_tile::Services {
                shared,
                ..tables::ANIMATION
            }));
        DRAWS.set(0);
        DIRTY.take();
        let commands = Self {
            map,
            companies,
            shared,
            command: commands,
            tunnel_bridge,
            water,
            ground,
            previous_animation,
            _masks: crate::test_kit::RoadTypeMasks::install(),
            _lock: lock,
        };
        commands.set_types(&tables::TYPE_AVAILABILITY);
        commands
    }
    /// The type availability table: `types` for the fixture's companies, out of the editor.
    pub(crate) fn set_types(&self, types: &crate::type_availability::Services) {
        let types = leak(crate::type_availability::Services {
            environment: leak(crate::services::EnvironmentServices {
                editor: not_in_editor,
                freeform_edges: not_in_editor,
            }),
            identity: self.companies.identity(&tables::COMPANY_IDENTITY),
            shared: self.shared,
            ..*types
        });
        TABLES.set(Some(Tables {
            types,
            ..installed()
        }));
    }

    /// The road command table.
    pub(crate) fn road() -> &'static crate::road_cmd::RoadCommandServices {
        installed().road
    }
    /// `_current_company = owner`.
    pub(crate) fn act_as(owner: Owner) {
        CURRENT.set(owner);
    }
    /// `_local_company = owner`.
    pub(crate) fn watch_as(owner: Owner) {
        LOCAL.set(owner);
    }
    /// `_settings_game.construction.freeform_edges = freeform`.
    pub(crate) fn set_freeform_edges(freeform: bool) {
        FREEFORM.set(freeform);
    }
    /// The number of `Random` draws since the last call.
    pub(crate) fn draws() -> u32 {
        DRAWS.replace(0)
    }
    /// The tiles marked dirty since the last call.
    pub(crate) fn dirty() -> Vec<TileIndex> {
        DIRTY.take().into_iter().map(TileIndex::from_base).collect()
    }
    /// `Company::Get(id)->infrastructure.water`.
    #[expect(unsafe_code, reason = "a read of the test's own company")]
    pub(crate) fn water_pieces(&self, id: u8) -> u32 {
        // SAFETY: The fixture's live record, which nothing borrows between calls.
        unsafe {
            (*self.companies.record(CompanyID::from_base(id)))
                .infrastructure
                .water
        }
    }
    /// The company's record.
    pub(crate) fn company(&self, id: u8) -> *mut crate::company_base::Company {
        self.companies.record(CompanyID::from_base(id))
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        crate::animated_tile::exchange(self.previous_animation);
        TABLES.set(None);
    }
}
