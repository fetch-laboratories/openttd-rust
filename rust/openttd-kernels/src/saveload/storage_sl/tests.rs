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
extern "C" fn noop() {}

/// Helper: bind shared, station, company, vehicle, and afterload service tables for `PSAC` reload.
fn wire_afterload_tables(
    map: &crate::map_func::fixture::TestMap,
    companies: &crate::test_kit::TestCompanies,
) -> (
    &'static crate::services::Services,
    crate::afterload::sequence::Services,
) {
    use crate::test_kit::leak;

    crate::viewport::testing::bind();
    crate::window::installed::install(&TEST_WINDOWS);
    let shared = leak(*map.shared());
    ORDERS.set(leak(crate::orders::Leaves {
        scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
            pool: crate::test_tables::NO_VEHICLES,
            shared,
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        }),
        ..crate::test_tables::ORDERS
    }));
    let vehicle_svc = leak(crate::vehicle::VehicleServices {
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
        shared,
        ..crate::test_tables::STATION_COMMANDS
    }));
    let session_svc = leak(crate::session::Services {
        company: company_svc,
        shared,
        ..crate::session::Services::TEST_TABLE
    });
    let afterload_svc = crate::afterload::sequence::Services {
        road: &crate::road_cmd::RoadCommandServices::TEST_TABLE,
        session: session_svc,
        show_script_debug_window_if_script_error: noop,
        vehicles: vehicle_svc,
    };
    (shared, afterload_svc)
}

/// Helper: seed four persistent storages, commit permanent values, write uncommitted test-mode
/// changes, save `PSAC`, and verify immediate live rollback before pool teardown.
fn seed_and_save_four_storages(
    codec: &TestCodec,
    storages: &TestStorages,
    tiles: [crate::tile_type::TileIndex; 3],
) -> Vec<u8> {
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_storage::{PersistentStorageMode, switch_mode};

    let [t_tile, i_tile, a_tile] = tiles;
    let ps0 = storages.add(0x3931_0001, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps1 = storages.add(0x3931_0002, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps2 = storages.add(0x3931_0003, GrfSpecFeature::GSF_INDUSTRIES, i_tile.base());
    let ps3 = storages.add(0x3931_0004, GrfSpecFeature::GSF_AIRPORTS, a_tile.base());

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

    let (status, saved) = codec.save(&PSAC);
    assert_eq!(status, Ok(()));
    assert_eq!(&saved[..4], b"PSAC");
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
    saved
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

/// `PSAC::save` calls `clear_changes` before writing (rolling back uncommitted test-mode writes
/// immediately in the live arrays as well as on disk), reloads committed values cleanly, resolves
/// town/industry/airport storage pointers through the production `CITY`/`INDY`/`STNN` chunk
/// `fix_pointers` handlers, and restores `(feature, tile)` metadata through production
/// `afterload::sequence::initialize_windows_and_caches`.
#[test]
#[expect(
    unsafe_code,
    reason = "exercises production saveload fixups and afterload dispatch across test pools"
)]
fn psac_save_clears_uncommitted_changes_and_reload_identifies_all_four_owners() {
    use super::super::chunks::RustChunkHandler;
    use super::super::industry_sl::INDY;
    use super::super::station_sl::STNN;
    use super::super::town_sl::CITY;
    use super::super::{OpenTTDSaveLoadServices, SaveLoadAction};
    use crate::afterload::sequence::initialize_windows_and_caches;
    use crate::industry::record::fixture::TestIndustries;
    use crate::industrytype::NativeVec;
    use crate::map_func::fixture::TestMap;
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_storage::PersistentStorageID;
    use crate::station_base::Airport;
    use crate::test_kit::{TestCompanies, TestStations};
    use crate::tile_type::TileIndex;
    use crate::tilearea::TileArea;
    use crate::town::record::fixture::TestTowns;

    crate::type_registry::reset_types();
    crate::airport_definitions::reset_airports();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let storages = TestStorages::new();
    let towns = TestTowns::new();
    let industries = TestIndustries::new();
    let mut stations = TestStations::new();
    let companies = TestCompanies::new();
    let map = TestMap::new(6, 6).with_shared(|sh| {
        sh.movement = &crate::test_tables::MOVEMENT;
        sh.station_pool = stations.slot();
        sh.station_commands = station_commands;
        sh.company_identity = company_identity;
    });
    let (shared, afterload_svc) = wire_afterload_tables(&map, &companies);

    let [t_tile, i_tile, a_tile] =
        [10 * 64 + 10, 12 * 64 + 12, 14 * 64 + 14].map(TileIndex::from_base);
    let town = towns.add_at(0, |t| t.xy = t_tile);
    let ind = industries.add_at(0, |i| i.location.tile = i_tile);
    let st = stations.add(crate::station_type::StationID::from_base(0), |s| {
        crate::base_station_base::set_xy(s, a_tile);
        Airport::set_area(
            s,
            TileArea {
                tile: a_tile,
                w: 1,
                h: 1,
            },
        );
    });
    crate::map_func::World::new(shared).make_airport(
        a_tile,
        crate::company_type::Owner::OWNER_NONE,
        crate::station_type::StationID::from_base(0),
        0,
        crate::water_map::WaterClass::Invalid,
    );

    let saved = seed_and_save_four_storages(&codec, &storages, [t_tile, i_tile, a_tile]);

    STORAGE_POOL.clean();
    let loaded = codec.load(&PSAC, &saved[4..]);
    assert_eq!(loaded.status, Ok(()));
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

    // Seed raw 1-based storage indices, fix pointers through CITY/INDY/STNN, and dispatch afterload.
    // SAFETY: Test-owned town, industry, and station records live for this call.
    unsafe {
        (*town).psa_list = NativeVec::from_vec(vec![
            std::ptr::without_provenance_mut(1),
            std::ptr::without_provenance_mut(2),
        ]);
        (*ind).psa = std::ptr::without_provenance_mut(3);
    }
    Airport::set_psa(st, std::ptr::without_provenance_mut(4));

    let sl_services = OpenTTDSaveLoadServices {
        shared,
        ..codec.services()
    };
    let fixed = TestCodec::read_with(&sl_services, SaveLoadAction::SLA_PTRS, &[], |sv| {
        CITY.fix_pointers(sv)?;
        INDY.fix_pointers(sv)?;
        STNN.fix_pointers(sv)
    });
    assert_eq!(fixed.status, Ok(()));
    // SAFETY: Live test records.
    let (town_psas, ind_psa) = unsafe { ((*town).psa_list.as_slice().to_vec(), (*ind).psa) };
    assert_eq!(town_psas, vec![reloaded[0].0, reloaded[1].0]);
    assert_eq!(ind_psa, reloaded[2].0);
    assert_eq!(Airport::psa(st), reloaded[3].0);

    crate::town::spatial::rebuild_town_kdtree(shared);
    initialize_windows_and_caches(&afterload_svc);
    assert_identified_storages(reloaded, [t_tile, i_tile, a_tile]);
    // Clear owner pointers before pool teardown.
    // SAFETY: As above.
    unsafe {
        (*town).psa_list = NativeVec::new();
        (*ind).psa = std::ptr::null_mut();
    }
    Airport::set_psa(st, std::ptr::null_mut());
}
