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

/// `PSAC::save` calls `clear_changes` before writing (rolling back uncommitted test-mode writes),
/// reloads the committed values cleanly, and `identify_storage_owners` restores `(feature, tile)`
/// across two town storages, one industry storage and one airport storage.
#[test]
#[expect(
    unsafe_code,
    reason = "attaches and inspects live test storages across town, industry and station pools"
)]
fn psac_save_clears_uncommitted_changes_and_reload_identifies_all_four_owners() {
    use crate::afterload::sequence::identify_storage_owners;
    use crate::industry::record::fixture::TestIndustries;
    use crate::industrytype::NativeVec;
    use crate::newgrf::GrfSpecFeature;
    use crate::newgrf_storage::{PersistentStorageID, PersistentStorageMode, switch_mode};
    use crate::test_kit::TestStations;
    use crate::tile_type::TileIndex;
    use crate::town::record::fixture::TestTowns;

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let storages = TestStorages::new();
    let towns = TestTowns::new();
    let industries = TestIndustries::new();
    let mut stations = TestStations::new();
    let shared = crate::services::Services {
        station_pool: stations.slot(),
        ..crate::test_tables::SHARED
    };

    let t_tile = TileIndex::from_base(0x101);
    let i_tile = TileIndex::from_base(0x202);
    let a_tile = TileIndex::from_base(0x303);
    let town = towns.add_at(0, |t| t.xy = t_tile);
    let ind = industries.add_at(0, |i| i.location.tile = i_tile);
    let st = stations.add(crate::station_type::StationID::from_base(0), |s| {
        // SAFETY: `TestStations::add` passes its live mutable station record.
        unsafe { (*s).members.airport.tile = a_tile };
    });

    let ps0 = storages.add(0x3931_0001, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps1 = storages.add(0x3931_0002, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile.base());
    let ps2 = storages.add(0x3931_0003, GrfSpecFeature::GSF_INDUSTRIES, i_tile.base());
    let ps3 = storages.add(0x3931_0004, GrfSpecFeature::GSF_AIRPORTS, a_tile.base());

    // Commit permanent values, then write uncommitted test-mode values that save must roll back.
    switch_mode(PersistentStorageMode::PSM_ENTER_GAMELOOP, true);
    for (idx, (ps, val)) in [(ps0, 11), (ps1, 22), (ps2, 33), (ps3, 44)]
        .into_iter()
        .enumerate()
    {
        ps.store_value(idx as u32, val);
        ps.clear_changes();
    }
    switch_mode(PersistentStorageMode::PSM_ENTER_TESTMODE, true);
    for (idx, ps) in [ps0, ps1, ps2, ps3].into_iter().enumerate() {
        ps.store_value(idx as u32, 999);
        assert_eq!(ps.get_value(idx as u32), 999);
    }

    let (status, saved) = codec.save(&PSAC);
    assert_eq!(status, Ok(()));
    assert_eq!(&saved[..4], b"PSAC");
    switch_mode(PersistentStorageMode::PSM_LEAVE_TESTMODE, true);
    switch_mode(PersistentStorageMode::PSM_LEAVE_GAMELOOP, true);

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
    // SAFETY: Test-owned town, industry and station records live for this call.
    unsafe {
        (*town).psa_list = NativeVec::from_vec(vec![reloaded[0].0, reloaded[1].0]);
        (*ind).psa = reloaded[2].0;
        (*st).members.airport.psa = reloaded[3].0;
    }

    identify_storage_owners(&shared);
    let actual: Vec<_> = reloaded
        .iter()
        .enumerate()
        .map(|(i, (_, r))| (r.grfid(), r.feature(), r.tile(), r.get_value(i as u32)))
        .collect();
    assert_eq!(
        actual,
        vec![
            (0x3931_0001, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile, 11),
            (0x3931_0002, GrfSpecFeature::GSF_FAKE_TOWNS, t_tile, 22),
            (0x3931_0003, GrfSpecFeature::GSF_INDUSTRIES, i_tile, 33),
            (0x3931_0004, GrfSpecFeature::GSF_AIRPORTS, a_tile, 44),
        ]
    );
    // Clear owner pointers before pool teardown.
    // SAFETY: As above.
    unsafe {
        (*town).psa_list = NativeVec::new();
        (*ind).psa = std::ptr::null_mut();
        (*st).members.airport.psa = std::ptr::null_mut();
    }
}
