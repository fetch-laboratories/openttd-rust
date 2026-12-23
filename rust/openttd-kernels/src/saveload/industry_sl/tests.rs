/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `INDY` over the production industry pool: the pool's two refusals, and the layouts the
//! original loaded differently, at versions 75, 160, 314 and 355; and the refusals of the builder's
//! two chunks.
#![deny(unsafe_code)]

use super::{IBLD, INDY, ITBL};
use crate::history_type::HISTORY_RECORDS;
use crate::industry::record::fixture::TestIndustries;
use crate::industry::{
    INDUSTRY_POOL, Industry, industry_type_build_data, reset_industry_type_build_data, wanted_inds,
};
use crate::industry_type::IndustryType;
use crate::newgrf_storage::{PersistentStorageRef, Services, test_storage};
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, CH_TABLE, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32, TestCodec,
    array, field, gamma,
};
use crate::saveload::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
use std::ffi::c_void;
use std::sync::MutexGuard;

fn lock() -> MutexGuard<'static, ()> {
    crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Read each live industry.
#[expect(unsafe_code, reason = "reads the production pool's live records")]
fn industries<T>(read: impl Fn(&Industry) -> T) -> Vec<T> {
    INDUSTRY_POOL
        .iter()
        // SAFETY: A live item, which nothing changes for the call.
        .map(|i| read(unsafe { &*i }))
        .collect()
}

/// `IndustryID(index)` narrows the row's index before the pool sees it: 65536 collides with a
/// loaded industry 0. An index at `IndustryID::End` is out of range. Both refusals keep the rows
/// loaded before.
#[test]
fn indy_rejects_out_of_range_and_repeated_indices() {
    let _lock = lock();
    let header = [field(FILE_U32, b"location.tile"), vec![0]].concat();
    let row = |index: u32, tile: u32| [gamma(index as usize), tile.to_be_bytes().to_vec()].concat();
    for (index, error) in [
        (63_999, None),
        (65_536, Some("Industry index 0 already in use")),
        (64_000, Some("Industry index 64000 out of range (64000)")),
    ] {
        let _industries = TestIndustries::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let (first, second) = (row(0, 17), row(index, 18));
        let loaded = codec.load(
            &INDY,
            &array(CH_SPARSE_TABLE, Some(&header), &[&first, &second]),
        );
        let mut kept = vec![(0, 17)];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((63_999, 18));
        }
        assert_eq!(
            industries(|i| (i.index.base(), i.location.tile.base())),
            kept,
            "index {index}"
        );
    }
}

extern "C" fn can_allocate_item() -> u8 {
    1
}
/// The codec's sprite group table with a storage table that makes [`test_storage`]s.
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    std::ptr::with_exposed_provenance(*TABLE.get_or_init(|| {
        let storage = crate::test_kit::leak(Services {
            can_allocate_item,
            new_storage: test_storage,
            ..Services::TEST_TABLE
        });
        let table = crate::newgrf_spritegroup::TEST_TABLE.with_storage(storage);
        Box::into_raw(Box::new(table)).expose_provenance()
    }))
}
extern "C" fn unused_random(_: *mut c_void) -> u32 {
    unreachable!()
}

/// `INDY` of `chunk` in a file of `version`, into an empty pool.
fn load(version: u16, chunk: &[u8]) -> TestIndustries {
    let pool = TestIndustries::new();
    let codec = TestCodec::new(SaveLoadVersion(version));
    let shared = crate::services::Services {
        sprite_groups,
        ..crate::services::fixture(std::ptr::null_mut(), unused_random)
    };
    let services = OpenTTDSaveLoadServices {
        shared: &raw const shared,
        ..codec.services()
    };
    let loaded = TestCodec::load_with(&services, &INDY, chunk);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0), "{version}");
    pool
}

/// The two staged halves of a loaded industry's produced slot: cargo, waiting, rate and the two
/// recorded months.
type Produced = (u8, u16, u8, [(u16, u16); 2]);

fn produced(i: &Industry) -> Vec<Produced> {
    i.produced
        .iter()
        .map(|p| {
            assert!(
                p.history[2..]
                    .iter()
                    .all(|h| (h.production, h.transported) == (0, 0))
            );
            let month = |n: usize| (p.history[n].production, p.history[n].transported);
            (p.cargo.base(), p.waiting, p.rate, [month(0), month(1)])
        })
        .collect()
}

fn accepted(i: &Industry) -> Vec<(u8, u16, i32)> {
    i.accepted
        .iter()
        .map(|a| {
            assert!(a.history.is_null() && a.accumulated_waiting == 0);
            (a.cargo.base(), a.waiting, a.last_accepted.base())
        })
        .collect()
}

/// The first and last staged values of the industry's storage, or none without one.
#[expect(unsafe_code, reason = "reads the storage the load made")]
fn storage(i: &Industry) -> Option<(i32, i32)> {
    // SAFETY: Null, or the storage `test_storage` made, which lives for the process.
    let psa = unsafe { PersistentStorageRef::of_shell(i.psa) }?;
    Some((psa.get_value(0), psa.get_value(15)))
}

/// An industry of the old array layout, at 75 or 160.
fn old_row(version: u16) -> Vec<u8> {
    let mut row = Vec::new();
    let words = |row: &mut Vec<u8>, values: &[u16]| {
        for value in values {
            row.extend(value.to_be_bytes());
        }
    };
    row.extend(17_u32.to_be_bytes());
    row.extend([2, 3]);
    row.extend(0_u32.to_be_bytes()); // town
    if version >= 78 {
        row.extend([5, 6]); // produced_cargo
    }
    words(&mut row, &[11, 12, 13]); // incoming_cargo_waiting
    words(&mut row, &[21, 22]); // produced_cargo_waiting
    row.extend([31, 32]); // production_rate
    if version >= 78 {
        row.extend([7, 8, 9]); // accepts_cargo
    }
    row.push(16); // prod_level
    words(&mut row, &[41, 42]); // this_month_production
    words(&mut row, &[51, 52]); // this_month_transported
    row.extend([0xEE; 2]);
    words(&mut row, &[61, 62]); // last_month_production
    words(&mut row, &[71, 72]); // last_month_transported
    words(&mut row, &[500]); // counter
    row.extend([4, 16, 9]); // type, owner, random_colour
    row.extend(1960_i32.to_be_bytes()); // last_prod_year
    row.extend([1, 2]); // was_cargo_delivered, founder
    row.extend(700_000_i32.to_be_bytes()); // construction_date
    row.push(3); // construction_type
    row.extend(700_001_i32.to_be_bytes()); // last_cargo_accepted_at[0]
    row.push(1); // selected_layout
    if version >= 76 {
        for value in 0..16_i32 {
            row.extend((value - 5).to_be_bytes()); // storage
        }
    }
    if version >= 82 {
        row.push(0xEE);
        words(&mut row, &[0xABCD]); // random
    }
    if version < 144 {
        row.extend([0xEE; 32]);
    }
    row
}

/// The array layouts before `SLV_EXTEND_INDUSTRY_CARGO_SLOTS` load two outputs and three inputs
/// from the staged arrays. A file without the cargo arrays leaves every slot without a cargo; a
/// file from `SLV_76` makes a storage of the 16 staged values. The last month alone is valid
/// history. The conversion of the acceptance dates then runs on what each file left.
#[test]
fn indy_loads_the_original_slots() {
    let _lock = lock();
    let months = [[(41, 51), (61, 71)], [(42, 52), (62, 72)]];
    for (version, outputs, inputs, psa, random) in [
        (160, [5, 6], [7, 8, 9], Some((-5, 10)), 0xABCD),
        (75, [0xFF; 2], [0xFF; 3], None, 0),
    ] {
        let row = old_row(version);
        let _pool = load(version, &array(CH_ARRAY, None, &[&row]));
        let loaded = industries(|i| {
            assert_eq!(
                produced(i),
                [
                    (outputs[0], 21, 31, months[0]),
                    (outputs[1], 22, 32, months[1]),
                ]
            );
            // Only the first input's date is in the file.
            assert_eq!(
                accepted(i),
                [
                    (inputs[0], 11, 700_001),
                    (inputs[1], 12, 0),
                    (inputs[2], 13, 0),
                ]
            );
            assert_eq!(storage(i), psa);
            assert_eq!(
                (i.location.w, i.prod_level, i.counter, i.r#type.base()),
                (2, 16, 500, 4)
            );
            assert_eq!((i.last_prod_year.base(), i.random), (1960, random));
            i.valid_history
        });
        assert_eq!(loaded, [0b10], "{version}");
        // `AfterLoadGame` gives the one date in the file to every slot with a valid cargo, and
        // `EconomyTime::MIN_DATE` to the others.
        crate::afterload::openttd_rust_afterload_industry_last_accepted();
        let dates = industries(|i| accepted(i).iter().map(|a| a.2).collect::<Vec<_>>());
        let expected = if inputs == [0xFF; 3] { 0 } else { 700_001 };
        assert_eq!(dates, [vec![expected; 3]], "{version}");
    }
}

/// From `SLV_EXTEND_INDUSTRY_CARGO_SLOTS` to `SLV_INDUSTRY_CARGO_REORGANISE` a file holds 16
/// slots each way. Each load clears the staged arrays but, as in the original,
/// `last_month_transported`: a file without that field gets the values of the file before.
#[test]
fn indy_keeps_the_staged_transported_cargo_of_the_file_before() {
    let _lock = lock();
    let header = |fields: &[(u8, &[u8])]| {
        let mut bytes: Vec<u8> = fields
            .iter()
            .flat_map(|(kind, name)| field(kind | 0x10, name))
            .collect();
        bytes.push(0);
        bytes
    };
    let all = header(&[
        (FILE_U8, b"produced_cargo"),
        (FILE_U16, b"last_month_production"),
        (FILE_U16, b"last_month_transported"),
        (FILE_U8, b"accepts_cargo"),
    ]);
    let bytes = |base: u8| [gamma(16), (base..base + 16).collect()].concat();
    let words = |base: u16| {
        let mut words = gamma(16);
        words.extend((base..base + 16).flat_map(u16::to_be_bytes));
        words
    };
    let row = [bytes(1), words(100), words(200), bytes(20)].concat();
    {
        let _pool = load(314, &array(CH_TABLE, Some(&all), &[&row]));
        industries(|i| {
            let slots = produced(i);
            assert_eq!(slots.len(), 16);
            assert_eq!(slots[0], (1, 0, 0, [(0, 0), (100, 200)]));
            assert_eq!(slots[15], (16, 0, 0, [(0, 0), (115, 215)]));
            let inputs = accepted(i);
            assert_eq!(
                (inputs.len(), inputs[0], inputs[15]),
                (16, (20, 0, 0), (35, 0, 0))
            );
            assert_eq!((storage(i), i.valid_history), (None, 0b10));
        });
    }
    let fewer = header(&[(FILE_U8, b"produced_cargo")]);
    let _pool = load(314, &array(CH_TABLE, Some(&fewer), &[&bytes(1)]));
    industries(|i| {
        let slots = produced(i);
        assert_eq!(slots[0], (1, 0, 0, [(0, 0), (0, 200)]));
        assert_eq!(slots[15], (16, 0, 0, [(0, 0), (0, 215)]));
        assert!(accepted(i).iter().all(|a| *a == (0xFF, 0, 0)));
    });
}

/// From `SLV_PRODUCTION_HISTORY` a file holds whole histories but, before
/// `SLV_INDUSTRY_NUM_VALID_HISTORY`, no mask of them: every month up to the oldest that is not
/// zero is taken as valid, over the slots that have a cargo.
#[test]
fn indy_assumes_the_valid_history_up_to_the_oldest_record() {
    let _lock = lock();
    let header = [
        field(FILE_STRUCT, b"accepted"),
        field(FILE_STRUCT, b"produced"),
        vec![0],
        field(FILE_U8, b"cargo"),
        field(FILE_U16, b"waiting"),
        vec![0],
        field(FILE_U8, b"cargo"),
        field(FILE_U8, b"rate"),
        field(FILE_STRUCT, b"history"),
        vec![0],
        field(FILE_U16, b"production"),
        field(FILE_U16, b"transported"),
        vec![0],
    ]
    .concat();
    // A produced slot whose record of `month` alone is not zero, in its transported cargo.
    let slot = |cargo: u8, month: usize| {
        let mut slot = [vec![cargo, 8], gamma(HISTORY_RECORDS)].concat();
        for n in 0..HISTORY_RECORDS {
            slot.extend([0, 0, 0, u8::from(n == month)]);
        }
        slot
    };
    let accepted_slots = [gamma(1), vec![7, 0, 9]].concat();
    let row =
        |slots: &[Vec<u8>]| [accepted_slots.clone(), gamma(slots.len()), slots.concat()].concat();
    let rows = [
        row(&[slot(1, 5), slot(2, 3), slot(0xFF, 20)]),
        row(&[slot(1, HISTORY_RECORDS - 1)]),
        // The current month is no record.
        row(&[slot(1, 0)]),
        row(&[]),
    ];
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let _pool = load(355, &array(CH_TABLE, Some(&header), &rows));
    assert_eq!(
        industries(|i| {
            assert_eq!(accepted(i), [(7, 9, 0)]);
            (i.produced.len(), i.valid_history)
        }),
        [
            (3, 0b11_1110),
            (1, (1 << HISTORY_RECORDS) - 2),
            (1, 0b10),
            (0, 0b10)
        ]
    );
}

/// `IBLD` holds no row or one: an empty array leaves the wanted industries alone, and a second row
/// is refused after the first has loaded.
#[test]
#[expect(unsafe_code, reason = "reads and writes the builder's field")]
fn ibld_accepts_an_empty_array_and_refuses_a_second_row() {
    let _lock = lock();
    let _industries = TestIndustries::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let header = [field(FILE_U32, b"wanted_inds"), vec![0]].concat();
    let (first, second) = (0x0102_0304_u32.to_be_bytes(), 5_u32.to_be_bytes());
    for (rows, wanted, error) in [
        (&[][..], 77, None),
        (&[&first[..]][..], 0x0102_0304, None),
        (
            &[&first[..], &second[..]][..],
            0x0102_0304,
            Some("Too many IBLD entries"),
        ),
    ] {
        // SAFETY: The builder's field, under the test's lock.
        unsafe { *wanted_inds() = 77 };
        let loaded = codec.load(&IBLD, &array(CH_TABLE, Some(&header), rows));
        assert_eq!(
            loaded.status,
            error.map_or(Ok(()), |_| Err(SL_STATUS_CORRUPT))
        );
        assert_eq!(loaded.error, error.unwrap_or("").as_bytes());
        // SAFETY: As above.
        assert_eq!(unsafe { *wanted_inds() }, wanted);
    }
}

/// `ITBL` resets every entry before it reads the first row, so an entry the chunk does not name
/// ends reset. An index at `NUM_INDUSTRYTYPES`, or a negative one as `uint`, is refused after the
/// rows before it have loaded.
#[test]
#[expect(unsafe_code, reason = "reads and writes the builder's entries")]
fn itbl_resets_unnamed_entries_and_refuses_an_index_out_of_range() {
    let _lock = lock();
    let _industries = TestIndustries::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let header = [
        field(FILE_U32, b"probability"),
        field(FILE_U8, b"min_number"),
        field(FILE_U16, b"target_count"),
        field(FILE_U16, b"max_wait"),
        field(FILE_U16, b"wait_count"),
        vec![0],
    ]
    .concat();
    let row = |index: usize| [gamma(index), vec![0, 0, 1, 2, 1, 0, 3, 0, 4, 0, 5]].concat();
    let entry = |it: u8| {
        // SAFETY: The builder's entry, under the test's lock.
        let e = unsafe { *industry_type_build_data(IndustryType::from_base(it)) };
        (
            e.probability,
            e.min_number,
            e.target_count,
            e.max_wait,
            e.wait_count,
        )
    };
    let last = usize::from(IndustryType::NUM_INDUSTRYTYPES.base()) - 1;
    for (index, refused) in [(last, false), (last + 1, true), (0x8000_0005, true)] {
        // SAFETY: As above.
        unsafe { (*industry_type_build_data(IndustryType::from_base(8))).probability = 99 };
        let (first, second) = (row(2), row(index));
        let loaded = codec.load(
            &ITBL,
            &array(CH_SPARSE_TABLE, Some(&header), &[&first, &second]),
        );
        if refused {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, b"Too many industry builder datas");
        } else {
            assert_eq!(loaded.status, Ok(()));
            assert_eq!(entry(last as u8), (0x102, 1, 3, 4, 5));
        }
        assert_eq!(entry(2), (0x102, 1, 3, 4, 5));
        assert_eq!(entry(8), (0, 0, 0, 1, 0));
        reset_industry_type_build_data();
    }
}
