/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `PSAC` over the production storage pool: the rows' indices and the pool's two refusals.
use super::PSAC;
use crate::newgrf_storage::evidence_tests::fixture::TestStorages;
use crate::newgrf_storage::{PersistentStorageRef, STORAGE_POOL};
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, CH_TABLE, FILE_I32, FILE_U32, TestCodec, array, field, gamma,
};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};

/// What a load left in the pool: each storage's index, `grfid` and values.
type Rows = Vec<(usize, u32, Vec<i32>)>;

/// `PSAC` of `chunk` in a file of `version`, over an empty pool: the load and the storages it
/// left.
#[expect(unsafe_code, reason = "loads of the test pool's live records")]
fn load(version: SaveLoadVersion, chunk: &[u8]) -> (crate::saveload::test_codec::Loaded, Rows) {
    let codec = TestCodec::new(version);
    let _storages = TestStorages::new();
    let loaded = codec.load(&PSAC, chunk);
    let rows = STORAGE_POOL
        .iter_slots()
        .map(|(index, record)| {
            // SAFETY: a live slot's record is a live storage.
            let ps = unsafe { PersistentStorageRef::of_live(record) };
            (
                index,
                ps.grfid(),
                (0..256).map(|pos| ps.get_value(pos)).collect(),
            )
        })
        .collect();
    (loaded, rows)
}

/// The table header of `_storage_desc`, the first field of type `grfid_type`.
fn header(grfid_type: u8) -> Vec<u8> {
    [
        field(grfid_type, b"grfid"),
        field(FILE_U32 | 0x10, b"storage"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index, `grfid` and the storage's values, as many as given.
fn row(index: Option<u32>, grfid: u32, length: usize, values: &[i32]) -> Vec<u8> {
    let mut bytes = index.map(|index| gamma(index as usize)).unwrap_or_default();
    bytes.extend(grfid.to_be_bytes());
    bytes.extend(gamma(length));
    for value in values {
        bytes.extend(value.to_be_bytes());
    }
    bytes
}

/// 256 values with `first` and `last` at the ends.
fn values(first: i32, last: i32) -> Vec<i32> {
    let mut values = vec![0; 256];
    (values[0], values[255]) = (first, last);
    values
}

/// `PSAC` loads sparse rows at their indices with their GRF IDs and values. It rejects an index
/// at `PersistentStorageID::End`, a high-bit index (reported as its unsigned value) and a
/// repeated index with the pool's messages, and keeps the rows loaded before.
#[test]
fn psac_rejects_out_of_range_and_repeated_indices() {
    let end = 0xFF000_u32;
    let full = values(i32::MIN, i32::MAX);
    let full_row = |index, grfid| row(Some(index), grfid, 256, &full);
    for (rows, error, kept) in [
        (
            vec![full_row(2, 0x0A0B_0C0D), full_row(5, 7)],
            None,
            vec![(2, 0x0A0B_0C0D), (5, 7)],
        ),
        (
            vec![full_row(1, 3), full_row(end, 4)],
            Some(format!(
                "PersistentStorage index {end} out of range ({end})"
            )),
            vec![(1, 3)],
        ),
        (
            vec![full_row(1, 3), full_row(0x8000_0005, 4)],
            Some("PersistentStorage index 2147483653 out of range (1044480)".to_owned()),
            vec![(1, 3)],
        ),
        (
            vec![full_row(4, 3), full_row(4, 4)],
            Some("PersistentStorage index 4 already in use".to_owned()),
            vec![(4, 3)],
        ),
    ] {
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let (loaded, left) = load(
            SaveLoadVersion::SAVEGAME_VERSION,
            &array(CH_SPARSE_TABLE, Some(&header(FILE_U32)), &rows),
        );
        match &error {
            None => assert_eq!(loaded.status, Ok(())),
            Some(message) => {
                assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
                assert_eq!(String::from_utf8(loaded.error).unwrap(), *message);
            }
        }
        let expected: Rows = kept
            .into_iter()
            .map(|(index, grfid)| (index, grfid, full.clone()))
            .collect();
        assert_eq!(left, expected, "{error:?}");
    }
}

/// `PSAC` publishes each storage before reading its row: a header whose `grfid` field has the
/// wrong type fails before any storage exists; a row cut short fails after the storages of it
/// and the rows before exist, with the values it held. Before `SLV_EXTEND_PERSISTENT_STORAGE`
/// a row holds 16 values, with no length, which fill the start of the 256.
#[test]
fn psac_publishes_storages_as_it_reads_and_imports_16_values() {
    let (loaded, left) = load(
        SaveLoadVersion::SAVEGAME_VERSION,
        &array(CH_TABLE, Some(&header(FILE_I32)), &[]),
    );
    assert!(loaded.status.is_err());
    assert_eq!(left, Rows::new());

    let first = row(None, 0x3931_2345, 256, &values(i32::MIN, i32::MAX));
    let partial = row(None, 0xAABB_CCDD, 256, &[-7]);
    let (loaded, left) = load(
        SaveLoadVersion::SAVEGAME_VERSION,
        &array(CH_TABLE, Some(&header(FILE_U32)), &[&first, &partial]),
    );
    assert!(loaded.status.is_err());
    let mut partial_values = vec![0; 256];
    partial_values[0] = -7;
    assert_eq!(
        left,
        [
            (0, 0x3931_2345, values(i32::MIN, i32::MAX)),
            (1, 0xAABB_CCDD, partial_values)
        ]
    );

    let mut old = 0x3931_2345_u32.to_be_bytes().to_vec();
    let mut old_values = vec![0; 16];
    (old_values[0], old_values[15]) = (i32::MIN, -393);
    for value in &old_values {
        old.extend(value.to_be_bytes());
    }
    let (loaded, left) = load(SaveLoadVersion(200), &array(CH_ARRAY, None, &[&old]));
    assert_eq!(loaded.status, Ok(()));
    old_values.resize(256, 0);
    assert_eq!(left, [(0, 0x3931_2345, old_values)]);
}

/// Minimal main-window handler and `RustWindows` hooks for `initialize_windows_and_caches`.
extern "C" fn ignore_invalidate(_: *mut crate::window_gui::WindowRecord, _: i32, _: u8) {}
static MAIN_HANDLERS: crate::window_gui::WindowHandlerTable =
    crate::window_gui::WindowHandlerTable {
        on_invalidate_data: ignore_invalidate,
        ..crate::window_gui::WindowHandlerTable::TEST_TABLE
    };
fn open_main_window() {
    let place = crate::geometry_type::Rect {
        left: 0,
        top: 0,
        right: 64,
        bottom: 64,
    };
    crate::window_func::testing::open_window(
        crate::window_type::WindowClass::WC_MAIN_WINDOW,
        crate::window_type::WindowNumber::from_base(0),
        place,
        Some(crate::viewport::testing::view(place)),
        &MAIN_HANDLERS,
    );
}
static TEST_WINDOWS: crate::window::installed::RustWindows =
    crate::window::installed::RustWindows {
        setup_colours_and_initial_window: open_main_window,
        ..crate::window::installed::NO_WINDOWS
    };

#[cfg(test)] // `tools/test-kernel-state.py` reads this file on its own.
thread_local! {
    static STATION_CMDS: std::cell::Cell<*const crate::station_cmd::CommandServicesTable> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static COMP_ID: std::cell::Cell<*const crate::company_identity::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static COMP_SVC: std::cell::Cell<*const crate::company::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static ORDERS: std::cell::Cell<*const crate::orders::Leaves> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static STATIONS: std::cell::RefCell<Option<crate::test_kit::TestStations>> =
        const { std::cell::RefCell::new(None) };
    static CATCHMENT: std::cell::Cell<*const crate::station::CatchmentServices> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static WORLD_SVC: std::cell::Cell<*const crate::genworld::WorldServices> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static TYPE_AVAIL: std::cell::Cell<*const crate::type_availability::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static VEHICLE_SVC: std::cell::Cell<*const crate::vehicle::VehicleServices> =
        const { std::cell::Cell::new(std::ptr::null()) };
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATION_CMDS.get()
}
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    COMP_ID.get()
}
extern "C" fn company_services() -> *const crate::company::Services {
    COMP_SVC.get()
}
extern "C" fn orders() -> *const crate::orders::Leaves {
    ORDERS.get()
}
extern "C" fn catchment_services() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}
extern "C" fn world_services() -> *const crate::genworld::WorldServices {
    WORLD_SVC.get()
}
extern "C" fn type_availability() -> *const crate::type_availability::Services {
    TYPE_AVAIL.get()
}
extern "C" fn vehicle_services() -> *const crate::vehicle::VehicleServices {
    VEHICLE_SVC.get()
}
extern "C" fn local_company() -> u8 {
    0
}
extern "C" fn null_unwind(
    _: *mut crate::session::OpenTTDSessionFrame,
) -> *mut crate::script_instance::ScriptUnwind {
    std::ptr::null_mut()
}
extern "C" fn new_station_at(
    index: crate::station_type::StationID,
    tile: crate::tile_type::TileIndex,
) -> *mut crate::base_station_base::BaseStation {
    STATIONS.with_borrow_mut(|stations| {
        stations
            .as_mut()
            .expect("fixture station pool")
            .add(index, |st| crate::base_station_base::set_xy(st, tile))
    })
}
extern "C" fn noop() {}
extern "C" fn noop_construct_at(_: u8, _: u16, _: u16) {}
extern "C" fn scripts_disabled() -> bool {
    false
}
extern "C" fn test_revision() -> *const crate::rev::RevisionVariables {
    use crate::services::ByteSpan;
    std::ptr::from_ref(crate::test_kit::leak(crate::rev::RevisionVariables {
        build_date: ByteSpan::EMPTY,
        content_version: ByteSpan::EMPTY,
        newgrf_version: 0x1503_0000,
        revision: ByteSpan::EMPTY,
        revision_hash: ByteSpan::EMPTY,
        revision_modified: 0,
        revision_year: ByteSpan::EMPTY,
        revision_tagged: 0,
    }))
}

/// Build a minimal container-v2 `NewGRF` containing only a count sprite and an Action 8 header
/// for `grfid`, so `load_new_grf` assigns distinct GRF IDs to the two baseset extra GRFs.
fn minimal_grf_v2(grfid: [u8; 4]) -> Vec<u8> {
    let mut bytes = vec![0x00, 0x00];
    bytes.extend_from_slice(&crate::sprite_file_type::GRF_CONT_V2_SIG);
    bytes.extend_from_slice(&27_u32.to_le_bytes()); // data_offset = 1 + 9 + 13 + 4
    bytes.push(0x00); // compression = 0
    bytes.extend_from_slice(&4_u32.to_le_bytes()); // sprite 0 length
    bytes.push(0xFF); // pseudo sprite
    bytes.extend_from_slice(&1_u32.to_le_bytes()); // sprite count = 1
    bytes.extend_from_slice(&8_u32.to_le_bytes()); // sprite 1 length
    bytes.push(0xFF); // pseudo sprite
    bytes.extend_from_slice(&[0x08, 0x08]); // Action 8, version 8
    bytes.extend_from_slice(&grfid);
    bytes.extend_from_slice(&[0x00, 0x00]); // empty name + description
    bytes.extend_from_slice(&0_u32.to_le_bytes()); // info section end
    bytes.extend_from_slice(&0_u32.to_le_bytes()); // sprite section end
    bytes
}

/// Build a minimal container-v2 base GRF with `count` blank `SpriteType::Normal` entries so
/// `load_string_width_table` resolves ASCII glyph sprites across all font sizes.
fn blank_sprites_grf_v2(count: u32) -> Vec<u8> {
    let data_offset = 1 + count * 9 + 4; // compression + count*(4+1+4) + info end
    let mut bytes = vec![0x00, 0x00];
    bytes.extend_from_slice(&crate::sprite_file_type::GRF_CONT_V2_SIG);
    bytes.extend_from_slice(&data_offset.to_le_bytes());
    bytes.push(0x00); // compression = 0
    for _ in 0..count {
        bytes.extend_from_slice(&4_u32.to_le_bytes()); // size = 4
        bytes.push(0xFD); // container v2 sprite-section reference
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // missing id -> empty Normal sprite
    }
    bytes.extend_from_slice(&0_u32.to_le_bytes()); // info section end
    // One 1x1 8bpp palette sprite (id = 1) shared by all info entries above.
    bytes.extend_from_slice(&1_u32.to_le_bytes()); // sprite id = 1
    bytes.extend_from_slice(&12_u32.to_le_bytes()); // record length
    bytes.push(0x04); // SpriteComponents::PALETTE, uncompressed
    bytes.push(0x00); // zoom = Normal (1x)
    bytes.extend_from_slice(&1_u16.to_le_bytes()); // height = 1
    bytes.extend_from_slice(&1_u16.to_le_bytes()); // width = 1
    bytes.extend_from_slice(&0_i16.to_le_bytes()); // x_offs = 0
    bytes.extend_from_slice(&0_i16.to_le_bytes()); // y_offs = 0
    bytes.extend_from_slice(&[0x01, 0x00]); // 1 plain pixel (index 0)
    bytes.extend_from_slice(&0_u32.to_le_bytes()); // sprite section end
    bytes
}

/// Install a minimal container-v2 graphics base set and null blitter so `after_load_game`'s
/// `gfx_load_sprites` completes without external base-set files.
fn install_empty_baseset() -> (
    crate::test_kit::TestDir,
    crate::fileio_func::fixture::TestSearchPaths,
) {
    use crate::base_media_base::Set;
    const EMPTY_GRF_V2: &[u8] = &[
        0x00, 0x00, b'G', b'R', b'F', 0x82, 0x0D, 0x0A, 0x1A, 0x0A, 0x05, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let dir = crate::test_kit::TestDir::new();
    let paths = crate::fileio_func::fixture::TestSearchPaths::new(&[&dir]);
    dir.write("baseset/base.grf", &blank_sprites_grf_v2(700));
    dir.write("baseset/empty.grf", EMPTY_GRF_V2);
    dir.write("baseset/OPENTTD.GRF", &minimal_grf_v2(*b"\xFFOT\x00"));
    dir.write("baseset/extra.grf", &minimal_grf_v2(*b"3931"));
    let mut set = crate::base_media_graphics::GraphicsSet::new();
    set.blitter = crate::base_media_graphics::BlitterType::BLT_8BPP;
    for file in &mut set.base.files {
        file.filename = crate::industrytype::NativeVec::from_vec(b"empty.grf".to_vec());
    }
    set.base.files[crate::base_media_graphics::GraphicsFileType::GFT_BASE.index()].filename =
        crate::industrytype::NativeVec::from_vec(b"base.grf".to_vec());
    set.base.files[crate::base_media_graphics::GraphicsFileType::GFT_EXTRA.index()].filename =
        crate::industrytype::NativeVec::from_vec(b"extra.grf".to_vec());
    crate::base_media_graphics::GraphicsSet::media().use_new_set(set);
    crate::gfxinit::testing::select("null");
    (dir, paths)
}

/// An empty engine `PoolCore` binding whose `clean` is a no-op during `setup_engines`.
fn empty_engine_pool() -> *const *mut crate::pool::PoolCore {
    use crate::pool::{NativeOps, PoolConfig, PoolCore};
    use crate::test_tables::{unreachable2, unreachable3};
    let core = Box::into_raw(PoolCore::new(
        PoolConfig {
            max_size: 1,
            growth_step: 1,
            cache: false,
            item_size: 1,
            assertions: false,
        },
        NativeOps {
            context: std::ptr::null_mut(),
            allocate: unreachable2,
            deallocate: unreachable3,
            set_index: unreachable3,
            destroy: unreachable2,
            post_destructor: unreachable2,
        },
    ));
    std::ptr::from_ref(crate::test_kit::leak(core))
}

/// Helper: install `gfxinit`/`newgrf_loading` and build the session and afterload tables.
fn wire_grf_and_session(
    shared: &'static crate::services::Services,
    comp_id: &'static crate::company_identity::Services,
    company_svc: &'static crate::company::Services,
    vehicle_svc: &'static crate::vehicle::VehicleServices,
) -> (
    &'static crate::session::Services,
    crate::afterload::sequence::Services,
) {
    use crate::test_kit::leak;

    let empty_pool = crate::test_tables::NO_VEHICLES;
    let station_world = leak(crate::station_service::World {
        shared,
        ..crate::station_service::World::TEST_TABLE
    });
    let schedule_svc = leak(crate::linkgraph_schedule::Services {
        graphs: leak(crate::linkgraph::live::Services {
            pool: empty_pool,
            shared,
            ..crate::test_tables::LINK_GRAPHS
        }),
        shared,
        stations: station_world,
        ..crate::linkgraph_schedule::Services::TEST_TABLE
    });
    let engine_caps = leak(crate::engine_capabilities::Services {
        pool: empty_pool,
        shared,
        vehicles: vehicle_svc,
        ..crate::engine_capabilities::TEST_TABLE
    });
    TYPE_AVAIL.set(leak(crate::type_availability::Services {
        capabilities: engine_caps,
        identity: comp_id,
        shared,
    }));
    VEHICLE_SVC.set(vehicle_svc);
    let engine_loader = leak(crate::engine_loading::Services {
        capabilities: engine_caps,
        construct_at: noop_construct_at,
        identity: comp_id,
        pool: empty_engine_pool(),
        shared,
        ..crate::engine_loading::Services::TEST_TABLE
    });
    let engine_svc = leak(crate::engine::Services {
        capabilities: engine_caps,
        company: company_svc,
        shared,
        ..crate::engine::Services::TEST_TABLE
    });
    let town_leaves = leak(crate::town::Leaves {
        houses: leak(crate::town::house::HouseServices {
            commands: &crate::test_tables::COMMANDS,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        }),
        ..crate::town::Leaves::TEST_TABLE
    });
    let house_resolver = leak(crate::town::resolver::ResolverServices {
        shared,
        towns: town_leaves,
    });
    let objects_svc = leak(crate::objects::ObjectServices {
        command: std::ptr::null(),
        company: company_svc,
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        resolver: std::ptr::null(),
        shared,
        towns: town_leaves,
    });
    crate::gfxinit::testing::install(&crate::gfxinit::testing::table(), shared, |grf| {
        grf.engine = engine_loader;
        grf.engines = engine_svc;
        grf.houses = house_resolver;
        grf.objects = objects_svc;
    });
    let session_svc = leak(crate::session::Services {
        company: company_svc,
        engines: engine_loader,
        schedule: schedule_svc,
        script_unwind: null_unwind,
        scripts_enabled: scripts_disabled,
        shared,
        station: station_world,
        town: town_leaves,
        world: world_services,
        ..crate::session::Services::TEST_TABLE
    });
    let afterload_svc = crate::afterload::sequence::Services {
        road: &crate::road_cmd::RoadCommandServices::TEST_TABLE,
        session: session_svc,
        show_script_debug_window_if_script_error: noop,
        vehicles: vehicle_svc,
    };
    (session_svc, afterload_svc)
}

/// Helper: bind shared, station, company, vehicle, graphics, and afterload service tables for
/// end-to-end `chunks::load_chunks` + `chunks::fix_pointers` + `after_load_game`.
fn wire_afterload_tables(
    map: &crate::map_func::fixture::TestMap,
    companies: &crate::test_kit::TestCompanies,
) -> (
    &'static crate::services::Services,
    &'static crate::session::Services,
    crate::afterload::sequence::Services,
) {
    use crate::test_kit::leak;

    crate::viewport::testing::bind();
    crate::window::installed::install(&TEST_WINDOWS);
    crate::engine_loading::reset_to_default_mapping();
    let shared = leak(*map.shared());
    CATCHMENT.set(leak(crate::station::CatchmentServices {
        shared,
        ..crate::station::CatchmentServices::TEST_TABLE
    }));
    let empty_pool = crate::test_tables::NO_VEHICLES;
    let orders_svc = leak(crate::orders::Leaves {
        pool: empty_pool,
        scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
            pool: empty_pool,
            shared,
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        }),
        ..crate::test_tables::ORDERS
    });
    ORDERS.set(orders_svc);
    WORLD_SVC.set(leak(crate::genworld::WorldServices::TEST_TABLE));
    let vehicle_svc = leak(crate::vehicle::VehicleServices {
        engine_pool: empty_pool,
        orders,
        ..crate::test_tables::VEHICLE
    });
    let comp_id = companies.identity(leak(crate::company_identity::Services {
        groups: leak(crate::fleet::GroupServices {
            shared,
            vehicles: vehicle_svc,
            ..crate::test_tables::FLEET_GROUPS
        }),
        ..crate::test_tables::COMPANY_IDENTITY
    }));
    COMP_ID.set(comp_id);
    let company_svc = leak(crate::company::Services {
        identity: comp_id,
        shared,
        ..crate::test_tables::COMPANY
    });
    COMP_SVC.set(company_svc);
    STATION_CMDS.set(leak(crate::station_cmd::CommandServicesTable {
        command: leak(crate::services::CommandServices {
            company: company_services,
            shared,
            ..crate::test_tables::COMMANDS
        }),
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        new_station_at,
        shared,
        ..crate::test_tables::STATION_COMMANDS
    }));
    let (session_svc, afterload_svc) =
        wire_grf_and_session(shared, comp_id, company_svc, vehicle_svc);
    (shared, session_svc, afterload_svc)
}

/// Helper: seed four persistent storages attached to town/industry/airport owners, commit
/// permanent values, write uncommitted test-mode changes, save `CITY`/`INDY`/`STNN`/`PSAC`
/// into one chunk stream, and verify immediate live rollback before pool teardown.
#[expect(
    unsafe_code,
    reason = "attaches and clears test PSA pointers on live fixture pool records"
)]
fn seed_and_save_owner_and_psac_chunks(
    sl_services: &super::super::OpenTTDSaveLoadServices,
    storages: &TestStorages,
    town: *mut crate::town::Town,
    ind: *mut crate::industry::record::Industry,
    st: *mut crate::base_station_base::BaseStation,
    tiles: [crate::tile_type::TileIndex; 3],
) -> Vec<u8> {
    use super::super::industry_sl::INDY;
    use super::super::station_sl::STNN;
    use super::super::town_sl::CITY;
    use crate::industrytype::NativeVec;
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_storage::{PersistentStorageID, PersistentStorageMode, switch_mode};
    use crate::station_base::Airport;

    let [t_tile, i_tile, a_tile] = tiles;
    let ps0 = storages.add(0x3931_0001, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps1 = storages.add(0x3931_0002, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps2 = storages.add(0x3931_0003, GrfSpecFeature::GSF_INDUSTRIES, i_tile.base());
    let ps3 = storages.add(0x3931_0004, GrfSpecFeature::GSF_AIRPORTS, a_tile.base());
    let [p0, p1, p2, p3] =
        [0, 1, 2, 3].map(|i| STORAGE_POOL.get(PersistentStorageID::from_base(i)));
    // SAFETY: Live test records receive live pool pointers before chunk serialization.
    unsafe {
        (*town).psa_list = NativeVec::from_vec(vec![p0, p1]);
        (*ind).psa = p2;
    }
    Airport::set_psa(st, p3);

    switch_mode(PersistentStorageMode::PSM_ENTER_GAMELOOP, true);
    for (ps, pos, val) in [
        (ps0, 0_u32, i32::MIN),
        (ps1, 0, 99),
        (ps2, 15, -393),
        (ps3, 255, 393),
    ] {
        ps.store_value(pos, val);
        ps.clear_changes();
    }
    switch_mode(PersistentStorageMode::PSM_ENTER_TESTMODE, true);
    for (ps, pos, tmp) in [(ps0, 0_u32, 4), (ps1, 0, 44), (ps2, 15, 5), (ps3, 255, 6)] {
        ps.store_value(pos, tmp);
        assert_eq!(ps.get_value(pos), tmp);
    }

    let mut stream = Vec::new();
    for handler in [
        &CITY as &'static dyn super::super::chunks::RustChunkHandler,
        &INDY,
        &STNN,
        &PSAC,
    ] {
        let (status, chunk) = TestCodec::save_with(sl_services, handler);
        assert_eq!(status, Ok(()));
        stream.extend_from_slice(&chunk);
    }
    stream.extend_from_slice(&0_u32.to_be_bytes());
    // Immediate live rollback check before pool teardown (`storage-console.inc:269-271`).
    assert_eq!(
        (
            ps0.get_value(0),
            ps1.get_value(0),
            ps2.get_value(15),
            ps3.get_value(255)
        ),
        (i32::MIN, 99, -393, 393)
    );
    switch_mode(PersistentStorageMode::PSM_LEAVE_TESTMODE, true);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);
    // SAFETY: Clear owner pointers before cleaning pools ahead of reload.
    unsafe {
        (*town).psa_list = NativeVec::new();
        (*ind).psa = std::ptr::null_mut();
    }
    Airport::set_psa(st, std::ptr::null_mut());
    stream
}

/// Helper: verify the four reloaded storages hold their expected `(grfid, feature, tile, value)`.
fn assert_identified_storages(
    reloaded: [(
        *mut crate::newgrf_storage::PersistentStorage,
        PersistentStorageRef,
    ); 4],
    tiles: [crate::tile_type::TileIndex; 3],
) {
    use crate::newgrf::GrfSpecFeature;

    let [t_tile, i_tile, a_tile] = tiles;
    let actual: Vec<_> = [
        (reloaded[0].1, 0_u32),
        (reloaded[1].1, 0),
        (reloaded[2].1, 15),
        (reloaded[3].1, 255),
    ]
    .into_iter()
    .map(|(r, pos)| (r.grfid(), r.feature(), r.tile(), r.get_value(pos)))
    .collect();
    assert_eq!(
        actual,
        vec![
            (
                0x3931_0001,
                GrfSpecFeature::GSF_FAKE_TOWNS,
                t_tile,
                i32::MIN
            ),
            (0x3931_0002, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile, 99),
            (0x3931_0003, GrfSpecFeature::GSF_INDUSTRIES, i_tile, -393),
            (0x3931_0004, GrfSpecFeature::GSF_AIRPORTS, a_tile, 393),
        ]
    );
}

/// Helper: populate one town, industry, and airport station on `tiles` and place the airport
/// tile on the map for the end-to-end save/reload test.
fn seed_owner_entities(
    shared: &crate::services::Services,
    towns: &crate::town::record::fixture::TestTowns,
    industries: &crate::industry::record::fixture::TestIndustries,
    tiles: [crate::tile_type::TileIndex; 3],
) -> (
    *mut crate::town::Town,
    *mut crate::industry::record::Industry,
    *mut crate::base_station_base::BaseStation,
) {
    use crate::station_base::Airport;
    use crate::station_type::StationID;
    use crate::tilearea::TileArea;

    let [t_tile, i_tile, a_tile] = tiles;
    let town = towns.add_at(0, |t| {
        t.xy = t_tile;
        t.townnametype = crate::strings_type::SPECSTR_TOWNNAME_START.base() as u16;
    });
    let ind = industries.add_at(0, |i| {
        i.location.tile = i_tile;
        i.town = town;
    });
    let owner = crate::company_type::Owner::from_base(0);
    let st = STATIONS.with_borrow_mut(|s| {
        s.as_mut().unwrap().add(StationID::from_base(0), |s| {
            crate::base_station_base::set_owner(s, owner);
            crate::base_station_base::set_xy(s, a_tile);
            crate::base_station_base::set_town(s, town);
            Airport::set_area(
                s,
                TileArea {
                    tile: a_tile,
                    w: 1,
                    h: 1,
                },
            );
        })
    });
    crate::map_func::World::new(shared).make_airport(
        a_tile,
        owner,
        StationID::from_base(0),
        0,
        crate::water_map::WaterClass::Invalid,
    );
    (town, ind, st)
}

/// Helper: load the saved chunk stream through `chunks::load_chunks` + `chunks::fix_pointers` +
/// `afterload::sequence::after_load_game`, verifying resolved owner pointers and `(feature, tile)`.
#[expect(
    unsafe_code,
    reason = "reads reloaded town, industry and storage pool slots after production saveload dispatch"
)]
fn reload_and_verify_owner_storages(
    shared: &crate::services::Services,
    sl_services: &super::super::OpenTTDSaveLoadServices,
    session_svc: &'static crate::session::Services,
    afterload_svc: &crate::afterload::sequence::Services,
    saved_stream: &[u8],
    tiles: [crate::tile_type::TileIndex; 3],
) {
    use super::super::SaveLoadAction;
    use super::super::chunks::{fix_pointers, load_chunks};
    use crate::afterload::sequence::after_load_game;
    use crate::base_station_base::Station;
    use crate::industry::INDUSTRY_POOL;
    use crate::industrytype::NativeVec;
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_storage::PersistentStorageID;
    use crate::session::Session;
    use crate::station_base::Airport;
    use crate::station_type::StationID;
    use crate::tile_type::TileIndex;
    use crate::town::TOWN_POOL;

    let loaded = TestCodec::read_with(
        sl_services,
        SaveLoadAction::SLA_LOAD,
        saved_stream,
        load_chunks,
    );
    assert_eq!(
        (loaded.status, loaded.unread),
        (Ok(()), 0),
        "load_chunks error: {}",
        String::from_utf8_lossy(&loaded.error)
    );
    assert_eq!(STORAGE_POOL.num_items(), 4);

    let reloaded = [0, 1, 2, 3].map(|i| {
        let ptr = STORAGE_POOL.get(PersistentStorageID::from_base(i));
        // SAFETY: Reloaded live storage pool slot.
        let r = unsafe { PersistentStorageRef::of_live(ptr) };
        assert_eq!(
            (r.feature(), r.tile()),
            (GrfSpecFeature::GSF_INVALID, TileIndex::from_base(0))
        );
        (ptr, r)
    });

    let fixed = TestCodec::read_with(sl_services, SaveLoadAction::SLA_PTRS, &[], fix_pointers);
    assert_eq!(fixed.status, Ok(()));
    let reloaded_town = TOWN_POOL.get(crate::town_type::TownID::from_base(0));
    let reloaded_ind = INDUSTRY_POOL.get(crate::industry_type::IndustryID::from_base(0));
    let reloaded_st = Station::get(shared, StationID::from_base(0));
    // SAFETY: Live reloaded records.
    let (town_psas, ind_psa) = unsafe {
        (
            (*reloaded_town).psa_list.as_slice().to_vec(),
            (*reloaded_ind).psa,
        )
    };
    assert_eq!(town_psas, vec![reloaded[0].0, reloaded[1].0]);
    assert_eq!(ind_psa, reloaded[2].0);
    assert_eq!(Airport::psa(reloaded_st), reloaded[3].0);

    let session = Session::new(session_svc, std::ptr::null_mut());
    crate::gamelog::reset();
    super::super::control::set_savegame_type(super::super::SavegameType::SGT_OTTD);
    crate::gamelog::start_action(crate::gamelog_internal::GamelogActionType::GLAT_LOAD);
    let Ok(()) = after_load_game(afterload_svc, &session) else {
        panic!("after_load_game failed on reloaded owner and PSAC chunks");
    };
    crate::gamelog::stop_action();
    assert_identified_storages(reloaded, tiles);
    // Clear owner pointers before pool teardown.
    // SAFETY: As above.
    unsafe {
        (*reloaded_town).psa_list = NativeVec::new();
        (*reloaded_ind).psa = std::ptr::null_mut();
    }
    Airport::set_psa(reloaded_st, std::ptr::null_mut());
}

/// `PSAC::save` calls `clear_changes` before writing (rolling back uncommitted test-mode writes
/// immediately in the live arrays as well as on disk); reloading the saved `CITY`/`INDY`/`STNN`/
/// `PSAC` chunk stream through production `chunks::load_chunks`, `chunks::fix_pointers`, and
/// `afterload::sequence::after_load_game` resolves all owner storage pointers and identifies
/// `(feature, tile)` for towns, industries, and airports.
#[test]
fn psac_save_clears_uncommitted_changes_and_reload_identifies_all_four_owners() {
    use super::super::OpenTTDSaveLoadServices;
    use crate::company_type::CompanyID;
    use crate::industry::INDUSTRY_POOL;
    use crate::industry::record::fixture::TestIndustries;
    use crate::map_func::fixture::TestMap;
    use crate::station_type::StationID;
    use crate::test_kit::{TestCompanies, TestStations};
    use crate::tile_type::TileIndex;
    use crate::town::TOWN_POOL;
    use crate::town::record::fixture::TestTowns;

    crate::type_registry::reset_types();
    crate::airport_definitions::reset_airports();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let (storages, towns, industries) =
        (TestStorages::new(), TestTowns::new(), TestIndustries::new());
    let stations = TestStations::new();
    let station_slot = stations.slot();
    STATIONS.set(Some(stations));
    let mut companies = TestCompanies::new();
    companies.add(CompanyID::from_base(0), |_| {});
    let map = TestMap::new(6, 6).with_shared(|sh| {
        sh.local_company = local_company;
        sh.movement = &crate::test_tables::MOVEMENT;
        sh.revision = test_revision;
        sh.station_pool = station_slot;
        sh.station_commands = station_commands;
        sh.station_catchment = catchment_services;
        sh.company_identity = company_identity;
        sh.type_availability = type_availability;
        sh.vehicles = vehicle_services;
    });
    let (_baseset_dir, _baseset_paths) = install_empty_baseset();
    let (shared, session_svc, afterload_svc) = wire_afterload_tables(&map, &companies);

    let tiles = [10 * 64 + 10, 12 * 64 + 12, 14 * 64 + 14].map(TileIndex::from_base);
    let (town, ind, st) = seed_owner_entities(shared, &towns, &industries, tiles);
    let sl_services = OpenTTDSaveLoadServices {
        orders: ORDERS.get(),
        schedule: session_svc.schedule,
        shared,
        ..codec.services()
    };
    let saved_stream =
        seed_and_save_owner_and_psac_chunks(&sl_services, &storages, town, ind, st, tiles);

    TOWN_POOL.clean();
    INDUSTRY_POOL.clean();
    STATIONS.with_borrow_mut(|s| s.as_mut().unwrap().remove(StationID::from_base(0)));
    STORAGE_POOL.clean();

    reload_and_verify_owner_storages(
        shared,
        &sl_services,
        session_svc,
        &afterload_svc,
        &saved_stream,
        tiles,
    );
    STATIONS.set(None);
}
