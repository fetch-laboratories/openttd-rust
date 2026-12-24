/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `PLYR` decoded through the codec in both load modes, its strings saved and loaded back, and
//! the manager faces `AfterLoadGame` gives the loaded companies. Expectations are
//! `company_sl.cpp`'s, `pool_func.hpp`'s and `afterload.cpp`'s.

use super::super::SL_STATUS_CORRUPT;
use super::super::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_STRING, FILE_STRUCT, FILE_U32, Loaded, TestCodec, array, field,
    gamma,
};
use super::*;
use crate::random_func::Randomizer;
use crate::test_kit::{TestCompanies, leak};
use std::cell::RefCell;

/// `SLE_FILE_STRINGID`, the file type of a string ID.
const FILE_STRINGID: u8 = 9;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The company pool.
    static COMPANIES: RefCell<TestCompanies> = RefCell::new(TestCompanies::new());
}

/// `new (company) Company(STR_SV_UNNAMED, is_ai)`.
extern "C" fn allocate_company(company: CompanyID, is_ai: bool) -> *mut Company {
    let c = COMPANIES.with_borrow_mut(|companies| {
        companies.add(company, |c| {
            c.name_1 = STR_SV_UNNAMED;
            c.is_ai = is_ai;
        })
    });
    c.record()
}

extern "C" fn command_post() -> &'static crate::command_post::Services {
    static POST: crate::command_post::Services = crate::command_post::Services {
        command,
        ..crate::test_tables::COMMAND_POST
    };
    &POST
}

extern "C" fn command() -> &'static crate::services::CommandServices {
    leak(crate::services::CommandServices {
        company: company_table,
        ..crate::test_tables::COMMANDS
    })
}

/// The company table over this thread's pool.
#[expect(unsafe_code, reason = "reads the thread's leaked identity table")]
extern "C" fn company_table() -> *const crate::company::Services {
    leak(crate::company::Services {
        // SAFETY: The identity table `fixture` leaked for this thread.
        identity: unsafe { &*crate::test_kit::company_identity() },
        allocate_company,
        ..crate::test_tables::COMPANY
    })
}

/// The codec's services and the shared table over an empty company pool.
fn fixture(codec: &TestCodec) -> (OpenTTDSaveLoadServices, &'static Services) {
    COMPANIES.set(TestCompanies::new());
    let randomizer = Box::into_raw(Box::new(Randomizer { state: [11, 12] }));
    crate::test_kit::set_company_identity(COMPANIES.with_borrow(|companies| {
        companies.identity(&crate::company_identity::Services {
            randomizer,
            ..crate::test_tables::COMPANY_IDENTITY
        })
    }));
    let shared = leak(Services {
        command_post,
        company_identity: crate::test_kit::company_identity,
        ..crate::test_tables::SHARED
    });
    let services = OpenTTDSaveLoadServices {
        shared,
        ..codec.services()
    };
    (services, shared)
}

/// The company at `index`.
#[expect(unsafe_code, reason = "reads a leaked record of the pool")]
fn company(index: u8) -> &'static Company {
    let record = COMPANIES.with_borrow(|companies| companies.record(CompanyID::from_base(index)));
    // SAFETY: A company of this test's pool, whose records are leaked.
    unsafe { record.as_ref() }.expect("a loaded company")
}

/// The companies of the preview.
#[expect(unsafe_code, reason = "reads the process-wide list")]
fn previewed() -> &'static [LoadCheckCompany] {
    // SAFETY: The codec's lock serializes the preview's list for the test.
    unsafe { (*LOAD_CHECK_COMPANIES.get()).as_slice() }
}

/// The keys of a company's allow list.
fn keys(c: &Company) -> Vec<&[u8]> {
    c.allow_list.iter().map(|key| &**key).collect()
}

/// A table of `fields` holding `rows`, each after its index.
fn sparse(fields: &[u8], rows: &[(usize, &[u8])]) -> Vec<u8> {
    let rows: Vec<Vec<u8>> = rows
        .iter()
        .map(|&(index, row)| [&gamma(index), row].concat())
        .collect();
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    array(CH_SPARSE_TABLE, Some(&[fields, &[0]].concat()), &rows)
}

/// The number of build records of the old AI in [`old_row`].
const BUILD_RECORDS: u8 = 2;
/// The performance of the current quarter in [`old_row`].
const PERFORMANCE: i32 = 0x0123_4567;

/// The flags of the livery `i` in the file.
fn in_use(i: u8) -> u8 {
    i % 3
}

/// A `PLYR` row of a savegame of `version`, from `SLV_34` to `SLV_SAVELOAD_LIST_LENGTH`, in
/// the original's field order: one past quarter, distinct colours for each livery and, from an
/// AI before `SLV_107`, the state of the old AI, whose bytes are all ones.
fn old_row(version: u16, name_1: u16, president_name_1: u16, is_ai: bool) -> Vec<u8> {
    let mut row = Vec::new();
    let mut put = |bytes: &[u8]| row.extend_from_slice(bytes);
    let wide = |value: i32| {
        if version < 65 {
            value.to_be_bytes().to_vec()
        } else {
            i64::from(value).to_be_bytes().to_vec()
        }
    };
    let economy = |performance: i32| {
        [
            &[0; 3 * 8][..],
            &7_i32.to_be_bytes(),
            &performance.to_be_bytes(),
        ]
        .concat()
    };
    let no_custom_name: &[u8] = if version < 84 { &[] } else { &[0] };
    put(&1_u32.to_be_bytes()); // name_2
    put(&name_1.to_be_bytes());
    put(no_custom_name);
    put(&president_name_1.to_be_bytes());
    put(&2_u32.to_be_bytes()); // president_name_2
    put(no_custom_name);
    put(&3_u32.to_be_bytes()); // face
    put(&4_i64.to_be_bytes()); // money
    put(&wide(5)); // current_loan
    put(&[6, 7]); // colour, money_fraction
    if version < 58 {
        put(&[0xFF]);
    }
    put(&[8]); // block_preview
    put(&vec![0xFF; if version < 94 { 2 } else { 4 }]);
    put(&9_u32.to_be_bytes()); // location_of_HQ
    put(&10_u32.to_be_bytes()); // last_build_coordinate
    put(&1950_i32.to_be_bytes()); // inaugurated_year
    put(&[0xFF; 4]);
    put(&[1, 0]); // num_valid_stat_ent, months_of_bankruptcy
    put(if version < 104 { &[0] } else { &[0, 0] }); // bankrupt_asked
    put(&11_i16.to_be_bytes()); // bankrupt_timeout
    put(&wide(12)); // bankrupt_value
    put(&[0; 39 * 8]); // yearly_expenses
    put(&[u8::from(is_ai)]);
    if version < 100 {
        put(&[0xFF]);
    }
    put(if version < 69 { &[0, 0] } else { &[0; 4] }); // engine_renew_list
    put(&[1, 0, 6, 0, 0, 0, 100, 1]); // the renewal settings
    if version >= 120 {
        put(&[0, 0, 1, 0, 2, 0, 3, 0, 4]); // the service intervals
    }
    if version < 144 {
        put(&[0xFF; 63]);
    }
    if is_ai && version < 107 {
        put(&[0xFF; 2 + 4 + 8]);
        put(&[BUILD_RECORDS]);
        put(&[0xFF; 3 + 2 * (4 + 4 + 2)]);
        put(&vec![0xFF; if version < 69 { 2 } else { 4 }]);
        put(&[0xFF; 18 + 20 + 32 + 64]);
        put(&[0xFF; BUILD_RECORDS as usize * (4 + 4 + 8)]);
    }
    put(&economy(PERFORMANCE));
    put(&economy(PERFORMANCE + 1));
    let liveries = match version {
        ..63 => 19,
        63..85 => 21,
        _ => 23,
    };
    for i in 0..liveries {
        put(&[in_use(i), 100 + i, 150 + i]);
    }
    row
}

/// The file's livery of each scheme, for the schemes the savegame's version lacks the one
/// they are given.
fn sources(version: u16) -> [u8; LS_END] {
    match version {
        // Buses and trucks over to trams.
        ..63 => [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 4, 5, 11, 12, 13, 14, 15, 16, 17, 18, 12, 13,
        ],
        63..85 => [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 4, 5, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ],
        _ => std::array::from_fn(|i| i as u8),
    }
}

/// Rows from before `SLV_GROUP_LIVERIES` load to their last byte in both load modes: every
/// livery is found under its present scheme, with the default colours where it was not in use
/// and both flags where it was, and an AI's state is skipped with each of its build records,
/// so that the economy after it is read in its place.
#[test]
fn old_rows_place_their_liveries_and_skip_the_old_ai() {
    for (version, is_ai) in [
        (62, false),
        (62, true),
        (63, false),
        (84, true),
        (120, true),
    ] {
        let codec = TestCodec::new(SaveLoadVersion(version));
        let (services, _) = fixture(&codec);
        let bytes = array(CH_ARRAY, None, &[&old_row(version, 0x70EA, 0x70E7, is_ai)]);
        let check = |c: &Company| {
            let finances = &c.finances;
            assert_eq!(finances.cur_economy.performance_history, PERFORMANCE);
            assert_eq!(
                finances.old_economy[0].performance_history,
                PERFORMANCE + 1,
                "version {version}"
            );
            assert_eq!((finances.num_valid_stat_ent, c.is_ai), (1, is_ai));
            assert_eq!((finances.current_loan, finances.bankrupt_value), (5, 12));
            assert_eq!(c.settings.engine_renew_money, 100);
            let primary = LiveryFlags::from_element(LiveryFlag::Primary);
            let secondary = LiveryFlags::from_element(LiveryFlag::Secondary);
            let liveries = sources(version).map(|i| match in_use(i) {
                0 => (LiveryFlags::EMPTY, 100, 150),
                _ => (primary | secondary, 100 + i, 150 + i),
            });
            let loaded = c.livery.map(|l| {
                (
                    l.in_use,
                    l.colour1.to_underlying(),
                    l.colour2.to_underlying(),
                )
            });
            assert_eq!(loaded, liveries, "version {version}");
        };

        let loaded = TestCodec::load_with(&services, &PLYR, &bytes);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        check(company(0));

        openttd_rust_load_check_companies_clear();
        let loaded = TestCodec::load_check_with(&services, &PLYR, &bytes);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        check(&previewed()[0].company);
        openttd_rust_load_check_companies_clear();
    }
}

/// The allow list loads in order from the vector of strings of `SLV_COMPANY_ALLOW_LIST` and
/// from the struct list that replaced it. A company's strings save and load back, and a face
/// style no longer known leaves the label empty.
#[test]
fn strings_load_from_both_allow_lists_and_save() {
    let string = |text: &[u8]| [gamma(text.len()), text.to_vec()].concat();
    let list = [gamma(2), string(b"beta"), string(b"alpha")].concat();
    let vector = field(FILE_STRING, b"allow_list");
    let structs = [
        field(FILE_STRUCT, b"allow_list"),
        vec![0],
        field(FILE_STRING, b"key"),
    ]
    .concat();
    for (version, fields) in [(335, vector), (341, structs)] {
        let codec = TestCodec::new(SaveLoadVersion(version));
        let (services, _) = fixture(&codec);
        let bytes = sparse(&fields, &[(3, &list)]);
        let loaded = TestCodec::load_with(&services, &PLYR, &bytes);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        assert_eq!(keys(company(3)), [&b"beta"[..], b"alpha"]);
    }

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let (services, _) = fixture(&codec);
    let c = CompanyRef(allocate_company(CompanyID::from_base(0), false));
    c.set_name(ByteSpan::of(b"Company"));
    c.set_president_name(ByteSpan::of(b"President"));
    assert!(c.allow_list_add(b"beta") && c.allow_list_add(b"alpha"));
    c.edit_face(|face| {
        crate::company_manager_face::set_company_manager_face_style(face, 2);
        face.bits = 77;
    });
    let (status, saved) = TestCodec::save_with(&services, &PLYR);
    assert_eq!(status, Ok(()));
    let known = b"default/face3";
    let at = saved.windows(known.len()).position(|w| w == known).unwrap();
    let mut unknown = saved.clone();
    unknown[at] = b'D';
    for (saved, label) in [(saved, &known[..]), (unknown, b"")] {
        let (services, _) = fixture(&codec);
        let loaded = TestCodec::load_with(&services, &PLYR, &saved[4..]);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        let c = company(0);
        assert_eq!(
            (&*c.name, &*c.president_name),
            (&b"Company"[..], &b"President"[..])
        );
        assert_eq!(keys(c), [&b"beta"[..], b"alpha"]);
        assert_eq!((c.face.bits, c.face.label()), (77, label));
    }
}

/// The preview replaces the old custom names and a name string ID no company has, keeps the
/// first company of an index, lists the companies by index and forgets them when cleared.
#[test]
fn load_check_replaces_unavailable_names() {
    openttd_rust_load_check_companies_clear();
    let codec = TestCodec::new(SaveLoadVersion(83));
    let (services, _) = fixture(&codec);
    let bytes = array(
        CH_ARRAY,
        None,
        &[&old_row(83, 15 << 11, (15 << 11) | 1, false)],
    );
    let loaded = TestCodec::load_check_with(&services, &PLYR, &bytes);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let c = &previewed()[0].company;
    assert_eq!(
        (c.name_1, c.president_name_1),
        (
            STR_GAME_SAVELOAD_NOT_AVAILABLE,
            STR_GAME_SAVELOAD_NOT_AVAILABLE
        )
    );
    drop(codec);
    openttd_rust_load_check_companies_clear();

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let (services, _) = fixture(&codec);
    let fields = [field(FILE_STRINGID, b"name_1"), field(FILE_STRING, b"name")].concat();
    let row =
        |name_1: u16, name: &[u8]| [&name_1.to_be_bytes()[..], &gamma(name.len()), name].concat();
    let start = SPECSTR_COMPANY_NAME_START.base() as u16;
    let end = SPECSTR_COMPANY_NAME_END.base() as u16;
    let rows = [
        (9, row(5, b"")),
        (2, row(5, b"Custom")),
        (9, row(start, b"")),
        (3, row(end - 1, b"")),
        (4, row(end, b"")),
        (5, row(0x70E5, b"")),
        (6, row(0x70E6, b"")),
        (7, row(0x70E7, b"")),
        (8, row(0x70E8, b"")),
    ];
    let rows: Vec<(usize, &[u8])> = rows.iter().map(|(i, row)| (*i, row.as_slice())).collect();
    let loaded = TestCodec::load_check_with(&services, &PLYR, &sparse(&fields, &rows));
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let names: Vec<_> = previewed()
        .iter()
        .map(|c| (c.index, c.company.name_1))
        .collect();
    let id = |base: u16| StringID::from_base(u32::from(base));
    assert_eq!(
        names,
        [
            (2, id(5)),
            (3, id(end - 1)),
            (4, STR_GAME_SAVELOAD_NOT_AVAILABLE),
            (5, id(0x70E5)),
            (6, id(0x70E6)),
            (7, id(0x70E7)),
            (8, STR_GAME_SAVELOAD_NOT_AVAILABLE),
            (9, STR_GAME_SAVELOAD_NOT_AVAILABLE),
        ]
    );
    openttd_rust_load_check_companies_clear();
    assert!(previewed().is_empty());
}

/// `CompanyID(index)` narrows the array index to 8 bits before the pool sees it: an index from
/// the pool's maximum on and one in use fail with the pool's messages, before the allocation
/// that would take any free slot for the invalid ID. A company whose table has no `name_1`
/// keeps the constructor's, no string.
#[test]
fn plyr_indices_narrow_then_meet_the_pools_checks() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let fields = field(FILE_U32, b"name_2");
    for (index, error) in [
        (0x102, ""),
        (15, "Company index 15 out of range (15)"),
        (255, "Company index 255 out of range (15)"),
        (0x100, "Company index 0 already in use"),
    ] {
        let (services, _) = fixture(&codec);
        let rows: [(usize, &[u8]); 2] = [(0, &[0, 0, 0, 1]), (index, &[0, 0, 0, 2])];
        let Loaded {
            status, error: e, ..
        } = TestCodec::load_with(&services, &PLYR, &sparse(&fields, &rows));
        assert_eq!(String::from_utf8_lossy(&e), error, "index {index}");
        assert_eq!((company(0).name_1, company(0).name_2), (STR_NULL, 1));
        if error.is_empty() {
            assert_eq!(status, Ok(()));
            assert_eq!(company(2).name_2, 2);
        } else {
            assert_eq!(status, Err(SL_STATUS_CORRUPT));
        }
    }
}

/// The faces of loaded companies: the oldest bits are converted, the gender and ethnicity bits
/// before `SLV_FACE_STYLES` give the style, and from there the label does, whatever its index
/// was. A company with an unknown label, which has none by then, draws a style and bits from
/// `_random`, in company order.
#[test]
#[expect(unsafe_code, reason = "reads the leaked identity table")]
fn loaded_faces_get_their_styles() {
    let mut codec = TestCodec::new(SaveLoadVersion(48));
    let add = |id: u8, style: u32, bits: u32, label: &'static [u8]| {
        let c = CompanyRef(allocate_company(CompanyID::from_base(id), false));
        c.edit_face(|face| {
            *face = CompanyManagerFace {
                style,
                bits,
                style_label: ByteSpan::of(label),
            };
        });
    };
    let face = |id: u8| {
        let face = &company(id).face;
        (face.style, face.bits, face.label())
    };

    let (_, shared) = fixture(&codec);
    add(0, 0, 0x8000_0000, b"");
    crate::afterload::openttd_rust_afterload_company_faces(shared);
    let converted = convert_from_old_company_manager_face(0x8000_0000);
    assert_eq!(face(0), (1, converted.bits, &b"default/face2"[..]));

    codec.set_version(SaveLoadVersion(354));
    let (_, shared) = fixture(&codec);
    add(0, 0, 0x8000_0002, b"");
    crate::afterload::openttd_rust_afterload_company_faces(shared);
    assert_eq!(face(0), (2, 0x8000_0002, &b"default/face3"[..]));

    codec.set_version(SaveLoadVersion::SLV_FACE_STYLES);
    let (_, shared) = fixture(&codec);
    add(0, 0, 5, b"");
    add(1, 3, 0x10, get_company_manager_face_spec(1).unwrap().label);
    add(2, 0, 5, b"");
    let mut expected = Randomizer { state: [11, 12] };
    crate::afterload::openttd_rust_afterload_company_faces(shared);
    assert_eq!(face(1), (1, 0x10, &b"default/face2"[..]));
    for id in [0, 2] {
        let mut random = CompanyManagerFace::default();
        crate::company_manager_face::randomise_company_manager_face(&mut random, &mut expected);
        assert_eq!(face(id), (random.style, random.bits, random.label()));
    }
    // SAFETY: The identity table `fixture` leaked.
    let identity = unsafe { &*(shared.company_identity)() };
    assert_eq!(identity.with_randomizer(|r| r.state), expected.state);
}
