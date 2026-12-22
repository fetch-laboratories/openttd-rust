/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The engine staging, and `ENGN` and `ENGS` of old savegames decoded through the codec.
//! Expectations are `engine_sl.cpp`'s. Every test holds the test codec, which serializes the
//! process-wide staging.

use super::super::strings_sl::{initialize_old_names, reset_old_names, with_old_names};
use super::super::test_codec::{CH_ARRAY, TestCodec, array, riff};
use super::*;
use crate::engine_type::EngineFlag;
use crate::test_kit::TestEngines;

/// The engine `id`.
fn id(id: u16) -> EngineID {
    EngineID::from_base(id)
}

/// A capability table over `engines`.
fn table(engines: &TestEngines) -> Capabilities {
    (crate::engine_capabilities::TEST_TABLE).with_pool(engines.slot())
}

/// Every copied field of `e`, in the original's order.
fn copied(e: EngineRef) -> (Vec<i64>, Vec<u8>) {
    (
        vec![
            e.intro_date().base().into(),
            e.age().into(),
            e.reliability().into(),
            e.reliability_spd_dec().into(),
            e.reliability_start().into(),
            e.reliability_max().into(),
            e.reliability_final().into(),
            e.duration_phase_1().into(),
            e.duration_phase_2().into(),
            e.duration_phase_3().into(),
            e.flags().base().into(),
            e.preview_asked().base().into(),
            e.preview_company().base().into(),
            e.preview_wait().into(),
            e.company_avail().base().into(),
            e.company_hidden().base().into(),
        ],
        e.name(),
    )
}

/// `GetTempDataEngine` appends an engine in its default state at the end of the staging, and
/// `CopyTempEngineData` copies the sixteen fields and the name to each pool engine below the
/// staging's size, leaves its other fields and the engines from that size on, and empties the
/// staging.
#[test]
fn staged_engines_copy_into_the_pool_and_the_staging_empties() {
    let _codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    reset_temp_engine_data();
    let first = get_temp_data_engine(id(0));
    assert_eq!(first.r#type(), VehicleType::VEH_INVALID);
    assert_eq!(first.preview_company(), CompanyID::Invalid);
    assert!(first.name().is_empty());
    first.set_age(-123);
    first.set_name(b"name\0bytes".to_vec());
    for i in 1..3 {
        assert_eq!(get_temp_data_engine(id(i)).index(), id(i));
    }

    let se = get_temp_data_engine(id(2));
    se.set_intro_date(crate::timer_game_calendar::CalendarDate::from_base(-1));
    se.set_age(2);
    se.set_reliability(3);
    se.set_reliability_spd_dec(4);
    se.set_reliability_start(5);
    se.set_reliability_max(6);
    se.set_reliability_final(7);
    se.set_duration_phase_1(8);
    se.set_duration_phase_2(9);
    se.set_duration_phase_3(10);
    se.set_flags(EngineFlags::from_base(11));
    se.set_preview_asked(CompanyMask::from_base(12));
    se.set_preview_company(CompanyID::from_base(13));
    se.set_preview_wait(14);
    se.set_company_avail(CompanyMask::from_base(15));
    se.set_company_hidden(CompanyMask::from_base(16));
    se.set_name(b"two".to_vec());
    let staged = copied(se);
    assert_eq!(
        staged.0,
        [-1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    );

    // Engine 1 is a hole; engine 3 is the first past the staging.
    let mut engines = TestEngines::new();
    for i in [0, 2, 3] {
        let mut e = Lifecycle::default();
        e.r#type = VehicleType::VEH_SHIP;
        e.age = 77;
        engines.add(id(i), e);
    }
    copy_temp_engine_data(&table(&engines));
    let get = |i| crate::engine_capabilities::get(&engines, id(i));
    assert_eq!(
        (get(0).age(), get(0).name()),
        (-123, b"name\0bytes".to_vec())
    );
    assert_eq!(copied(get(2)), staged);
    assert_eq!(get(2).r#type(), VehicleType::VEH_SHIP);
    assert_eq!((get(3).age(), get(3).name()), (77, Vec::new()));
    assert_eq!(with_temp_engine(|engines| engines.len()), 0);
}

/// `ENGN` before table headers. At version 30 `intro_date` and `age` are unsigned 16-bit
/// values, `company_avail` is one byte, there is no name and the previews are cancelled; at
/// version 83 the dates have 32 bits and the name is still absent.
#[test]
fn old_engn_widens_dates_and_cancels_previews() {
    for (version, dates) in [
        (30_u16, vec![0xFF, 0xFE, 0x80, 0x01]),
        (83, vec![0, 0, 0xFF, 0xFE, 0, 0, 0x80, 0x01]),
    ] {
        let codec = TestCodec::new(SaveLoadVersion(version));
        reset_temp_engine_data();
        let mut row = dates;
        for value in 1..=8_u16 {
            row.extend(value.to_be_bytes()); // reliability ... duration_phase_3
        }
        row.push(0xEE); // lifelength, before SLV_121
        row.push(0b111); // flags, with the offer window open
        row.push(0xEE); // preview_company_rank, before SLV_179
        row.push(9); // preview_wait
        if version < 45 {
            row.push(0xEE);
        }
        row.push(0xFF); // company_avail, before SLV_104
        row.extend([0xEE; 16]);
        let loaded = codec.load(&ENGN, &array(CH_ARRAY, None, &[&row]));
        assert_eq!(loaded.status, Ok(()), "version {version}");
        assert_eq!(loaded.unread, 0, "version {version}");
        assert_eq!(
            copied(get_temp_data_engine(id(0))),
            (
                vec![
                    0xFFFE, 0x8001, 1, 2, 3, 4, 5, 6, 7, 8, 0b011, 0xFFFF, 0xFF, 9, 0xFF, 0
                ],
                Vec::new()
            ),
            "version {version}"
        );
        reset_temp_engine_data();
    }
}

/// A row of `ENGN` that ends early leaves the engine staged with what was read of it.
#[test]
fn a_cut_engn_row_keeps_what_was_read() {
    let codec = TestCodec::new(SaveLoadVersion(30));
    reset_temp_engine_data();
    let loaded = codec.load(&ENGN, &[CH_ARRAY, 39, 0x12, 0x34]);
    assert!(loaded.status.is_err());
    let e = get_temp_data_engine(id(0));
    assert_eq!(e.intro_date().base(), 0x1234);
    assert!(!e.flags().test(EngineFlag::Available));
    reset_temp_engine_data();
}

/// `ENGS` gives each of the 256 staged engines the old custom name its string names, or none,
/// and `CopyTempEngineData` gives the names to the engines.
#[test]
fn engs_names_reach_the_engines() {
    let codec = TestCodec::new(SaveLoadVersion(36));
    reset_temp_engine_data();
    initialize_old_names();
    with_old_names(|names| {
        names[5] = b"Five\0junk".to_vec();
        names[6] = b"\xA4uro".to_vec();
    });
    let mut strings = vec![0_u8; 512];
    // `TEXT_TAB_OLD_CUSTOM` strings 5 and 6, for engines 1 and 255.
    strings[2..4].copy_from_slice(&0x7805_u16.to_be_bytes());
    strings[510..512].copy_from_slice(&0x7806_u16.to_be_bytes());
    let loaded = codec.load(&ENGS, &riff(&strings));
    assert_eq!(loaded.status, Ok(()));
    reset_old_names();
    assert_eq!(with_temp_engine(|engines| engines.len()), 256);

    let mut engines = TestEngines::new();
    for i in [0, 1, 255, 256] {
        let e = engines.add(id(i), Lifecycle::default());
        e.set_name(b"before".to_vec());
    }
    copy_temp_engine_data(&table(&engines));
    let name = |i| crate::engine_capabilities::get(&engines, id(i)).name();
    assert_eq!(name(0), b"");
    assert_eq!(name(1), b"Five");
    assert_eq!(name(255), "\u{20AC}uro".as_bytes());
    assert_eq!(name(256), b"before");
}
