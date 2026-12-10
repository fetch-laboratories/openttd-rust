/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action 0F parsing and town-name generation.
//!
//! The action bytes are those of `GrfTownNames` in
//! `tools/simulation/newgrf-loading-console.cpp`, and `name-oracle.txt` is the unchanged
//! original's log for them (see its header). The reload phase is exercised by parsing again
//! after `clean_up`. Status and error leaves only record the Rust decision. The console keeps
//! native style lookup and display through `GetGRFTownNameName` and `GetString`, the
//! truncated file's loader error, and founding towns with these styles.
//!
//! The town-name and text lists and the loader's state are process-wide; the test holds
//! `GLOBAL_LOCK`, which serializes every access to them, and the fixture's tables live for
//! the whole test.
#![deny(unsafe_code)]
use super::*;
use crate::newgrf_config::{GRFConfig, GRFError, GRFStatus};
use crate::newgrf_loading::{Services as LoadingServices, TEST_TABLE};
use crate::table::strings::STR_NEWGRF_ERROR_INVALID_ID;
use crate::test_tables::SHARED;
use std::mem::MaybeUninit;
use std::ptr::{addr_of_mut, null_mut};
use std::sync::Mutex;

static STATUSES: Mutex<Vec<GRFStatus>> = Mutex::new(Vec::new());
static ERRORS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// GRFID, language, returned string ID and bytes of one text table row.
type TextRow = (u32, u8, u32, Vec<u8>);
static TEXT_ROWS: Mutex<Vec<TextRow>> = Mutex::new(Vec::new());

extern "C" fn set_status(_: *mut GRFConfig, status: GRFStatus) {
    STATUSES.lock().unwrap().push(status);
}
extern "C" fn errors_find(_: *mut GRFConfig, _: u32) -> *mut GRFError {
    null_mut()
}
extern "C" fn errors_emplace_back(
    _: *mut GRFConfig,
    _: StringID,
    _: u32,
    message: StringID,
) -> *mut GRFError {
    ERRORS.lock().unwrap().push(message.0);
    std::ptr::dangling_mut()
}
extern "C" fn set_param_value(_: *mut GRFError, _: usize, _: u32) {}
#[allow(unsafe_code, reason = "reads the GRFID of the fixture's file record")]
extern "C" fn grf_file_id(file: *const c_void) -> u32 {
    // SAFETY: `file` is a GRFID the fixture leaked for the process (`Fixture::load`).
    unsafe { file.cast::<u32>().read() }
}
extern "C" fn grf_file_version(_: *const c_void) -> u8 {
    8
}
#[allow(
    unsafe_code,
    reason = "the text visitor's callback signature and its borrowed text bytes"
)]
unsafe extern "C" fn visit_text(
    _: *const c_void,
    grfid: u32,
    _: u32,
    language: u8,
    _: u32,
    returned: u32,
    text: ByteSpan,
) {
    // SAFETY: The visitor passes a live span of the text table's bytes for the call.
    let bytes = unsafe { std::slice::from_raw_parts(text.data, text.size) }.to_vec();
    TEXT_ROWS
        .lock()
        .unwrap()
        .push((grfid, language, returned, bytes));
}
extern "C" fn random(_: *mut c_void) -> u32 {
    unreachable!()
}

fn text(prob: u8, value: &[u8]) -> Vec<u8> {
    [&[prob], value, &[0]].concat()
}
fn grfid(id: [u8; 4]) -> u32 {
    u32::from_le_bytes(id)
}
fn actions_a() -> Vec<Vec<u8>> {
    vec![
        [&[0x01, 1, 2, 0, 8][..], &text(1, b"Al"), &text(127, b"Be")].concat(),
        // A repeated definition appends a second part list.
        [&[0x01, 1, 1, 8, 4][..], &text(5, b"ton")].concat(),
        [
            &[0x02, 1, 3, 12, 0][..],
            &text(0, b"X"),
            &text(3, b"Y"),
            &text(0, b"Z"),
        ]
        .concat(),
        // Two localized names; bit 7 of the second language is cleared. A 32-bit count
        // follows the x86 shift masking of the original GB.
        [
            &[0x83, 0x7F][..],
            b"Alpha\0\x81Alpha US\0\0",
            &[2, 2, 16, 2, 0x81, 0x01, 0x82, 0x02, 1, 30, 32],
            &text(1, b" Hill"),
        ]
        .concat(),
        [
            &[0x84, 0x7F][..],
            b"Beta\0\0",
            &[1, 2, 0, 16, 0xFF, 0x03],
            &text(1, b"Q"),
        ]
        .concat(),
    ]
}
fn actions_bad() -> Vec<Vec<u8>> {
    vec![
        [&[0x05, 1, 1, 0, 1][..], &text(1, b"ok")].concat(),
        [
            &[0x80, 0x7F][..],
            b"Bad\0\0",
            &[1, 2, 0, 1],
            &text(1, b"ok"),
            &[0x81, 0x10],
        ]
        .concat(),
    ]
}
fn actions_b() -> Vec<Vec<u8>> {
    vec![
        [
            &[0x85, 0x7F][..],
            b"Gamma\0\0",
            &[1, 1, 0, 1],
            &text(1, b"Gam\x9e"),
        ]
        .concat(),
    ]
}
fn actions_short() -> Vec<Vec<u8>> {
    // The reference byte of the last part is missing.
    vec![
        [
            &[0x81, 0x7F][..],
            b"Short\0\0",
            &[2, 1, 0, 3],
            &text(2, b"Short"),
            &[3, 4, 4],
            &text(1, b"ort"),
            &[0x82],
        ]
        .concat(),
    ]
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        write!(out, "{b:02X}").unwrap();
        out
    })
}

struct Fixture {
    shared: crate::services::Services,
    text: crate::newgrf_text::Services,
    engine: Box<MaybeUninit<crate::engine_loading::Services>>,
    loading: LoadingServices,
}
impl Fixture {
    #[allow(
        unsafe_code,
        reason = "writes the one field of the zeroed engine table"
    )]
    fn new() -> Box<Self> {
        let mut shared = SHARED;
        shared.grf_file_id = grf_file_id;
        shared.grf_file_version = grf_file_version;
        let mut f = Box::new(Self {
            shared,
            text: crate::newgrf_text::test_services(),
            engine: Box::new(MaybeUninit::zeroed()),
            loading: TEST_TABLE,
        });
        // Only `shared` of this zeroed table is ever read, through raw pointers.
        // SAFETY: The fresh boxed table, which nothing else reaches yet.
        unsafe {
            addr_of_mut!((*f.engine.as_mut_ptr()).shared).write(&raw const f.shared);
        }
        f.loading.engine = f.engine.as_ptr();
        f.loading.text = &raw const f.text;
        f.loading.set_status = set_status;
        f.loading.errors_find = errors_find;
        f.loading.errors_emplace_back = errors_emplace_back;
        f.loading.set_param_value = set_param_value;
        f
    }
    /// One file's actions in order; a read failure ends the file, as the loader's error frame.
    #[allow(
        unsafe_code,
        reason = "the loader's process-wide state and the action reader"
    )]
    fn load(&self, id: &[u8; 4], actions: &[Vec<u8>]) -> bool {
        // The file record lives for the whole test process, as the loader's GRFFile does.
        let grf = Box::leak(Box::new(grfid(*id)));
        let state = newgrf_loading::cur_gps();
        // SAFETY: The module's contract: the loader state, serialized by the lock.
        unsafe {
            (*state).grffile = std::ptr::from_mut(grf).cast();
            (*state).skip_sprites = 0;
        }
        for action in actions {
            // SAFETY: `action` outlives the reader and is not written.
            let mut reader = unsafe { ByteReader::new(action.as_ptr(), action.len()) };
            // SAFETY: The module's contract; the fixture's tables are live.
            if unsafe { feature_town_name(&self.loading, &mut reader) }.is_err() {
                return false;
            }
            // Other files' actions are skipped after a disable; this file has none left.
            // SAFETY: As above; one field-sized read.
            if unsafe { (*newgrf_loading::cur_gps()).skip_sprites } < 0 {
                return true;
            }
        }
        true
    }
    #[allow(unsafe_code, reason = "clears and initialises the process-wide lists")]
    fn load_all(&mut self) {
        // SAFETY: The module's contract.
        unsafe {
            clean_up_grf_town_names();
            crate::newgrf_text::clean_up_strings();
        }
        assert!(self.load(b"TNA5", &actions_a()));
        assert!(self.load(b"TNX5", &actions_bad()));
        assert!(self.load(b"TNB5", &actions_b()));
        assert!(!self.load(b"TNS5", &actions_short()));
        // SAFETY: The module's contract.
        unsafe { init_grf_town_generator_names() };
    }
    #[allow(unsafe_code, reason = "generates from the process-wide lists")]
    fn name(id: u32, gen_: u16, seed: u32) -> Vec<u8> {
        let mut out = Vec::new();
        // SAFETY: The module's contract.
        unsafe {
            grf_town_name_generate(&mut |part| out.extend_from_slice(part), id, gen_, seed);
        };
        out
    }
}
impl Drop for Fixture {
    #[allow(
        unsafe_code,
        reason = "clears the process-wide lists and the loader state"
    )]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe {
            clean_up_grf_town_names();
            crate::newgrf_text::clean_up_strings();
            let state = newgrf_loading::cur_gps();
            (*state).grffile = null_mut();
            (*state).skip_sprites = 0;
        }
    }
}

#[allow(unsafe_code, reason = "reads the process-wide lists")]
fn names() -> Vec<StringID> {
    // SAFETY: The module's contract; the slice is copied before the next list change.
    unsafe { get_grf_town_name_list() }.to_vec()
}
/// `GetGRFTownNameId`.
#[allow(unsafe_code, reason = "reads the process-wide lists")]
fn name_id(gen_: u16) -> u32 {
    // SAFETY: The module's contract.
    unsafe { get_grf_town_name_id(gen_) }
}
/// `GetGRFTownNameType`.
#[allow(unsafe_code, reason = "reads the process-wide lists")]
fn name_type(gen_: u16) -> u16 {
    // SAFETY: The module's contract.
    unsafe { get_grf_town_name_type(gen_) }
}
/// Whether `GetGRFTownName` finds the file's town names.
#[allow(unsafe_code, reason = "reads the process-wide lists")]
fn has_town_name(grfid: u32) -> bool {
    // SAFETY: The module's contract.
    !unsafe { get_grf_town_name(grfid) }.is_null()
}

#[test]
fn action_0f_parsing_and_generation_match_the_original() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    STATUSES.lock().unwrap().clear();
    ERRORS.lock().unwrap().clear();
    let mut f = Fixture::new();
    f.load_all();
    let first = names();

    // Style order, then the fallback past the last style.
    assert_eq!(first.len(), 4);
    let ids = [*b"TNA5", *b"TNA5", *b"TNB5", *b"TNS5"].map(grfid);
    for (gen_, id) in (0_u16..).zip(ids) {
        assert_eq!(name_id(gen_), id);
    }
    assert_eq!(name_type(1), 1);
    assert_eq!(name_id(4), 0);
    assert_eq!(u32::from(name_type(4)), SPECSTR_TOWNNAME_START.0);

    let (tna, tnb, tns, tnx) = (
        grfid(*b"TNA5"),
        grfid(*b"TNB5"),
        grfid(*b"TNS5"),
        grfid(*b"TNX5"),
    );
    // A repeated definition, the recursive final definition and the second file.
    assert_eq!(Fixture::name(tna, 0, 0), b"Y Hill");
    assert_eq!(Fixture::name(tna, 0, u32::MAX), b"Alton Hill");
    assert_eq!(Fixture::name(tna, 0, 0x0003_0000), b"Beton Hill");
    assert_eq!(Fixture::name(tna, 1, 0), b"Q");
    assert_eq!(Fixture::name(tna, 1, 0xFFFF), b"Y Hill");
    assert_eq!(Fixture::name(tnb, 0, 0), "Gam\u{20ac}".as_bytes());
    // The invalid reference deleted its entry and disabled its file.
    assert!(!has_town_name(tnx));
    assert_eq!(Fixture::name(tnx, 0, 0), b"");
    assert_eq!(*STATUSES.lock().unwrap(), [GRFStatus::GCS_DISABLED]);
    assert_eq!(*ERRORS.lock().unwrap(), [STR_NEWGRF_ERROR_INVALID_ID.0]);
    // The read failure of the truncated file keeps the parts read before it.
    assert_eq!(Fixture::name(tns, 0, 0), b"Shortort");

    check_oracle(&first);

    // The second load of `ReloadNewGRFData` behaves as the first.
    f.load_all();
    assert_eq!(names().len(), first.len());
    check_oracle(&names());
}

#[allow(
    unsafe_code,
    reason = "visits the process-wide text table and runs the built-in generator"
)]
fn check_oracle(list: &[StringID]) {
    let builtin = crate::services::fixture(null_mut(), random);
    let mut styles = 0;
    let mut samples = 0;
    TEXT_ROWS.lock().unwrap().clear();
    // SAFETY: The module's contract.
    unsafe { crate::newgrf_text::visit(std::ptr::null(), visit_text) };
    let rows = std::mem::take(&mut *TEXT_ROWS.lock().unwrap());
    for row in include_str!("name-oracle.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let field: Vec<&str> = row.split(' ').collect();
        let gen_: u16 = field[1].parse().unwrap();
        if field[0] == "style" {
            styles += 1;
            let id = u32::from_str_radix(field[2], 16).unwrap();
            assert_eq!(name_id(gen_), id, "{row}");
            assert_eq!(u32::from(name_type(gen_)), field[3].parse::<u32>().unwrap());
            if field[4] == "true" {
                // The console's default language selects the US name of the first style.
                let name = list[usize::from(gen_)].0;
                let language = if gen_ == 0 { 1 } else { 0x7F };
                let matched: Vec<_> = rows
                    .iter()
                    .filter(|(g, l, r, _)| *g == id && *l == language && *r == name)
                    .collect();
                assert_eq!(matched.len(), 1, "{row}");
                assert_eq!(hex(&matched[0].3), field[5], "{row}");
            }
        } else {
            samples += 1;
            let seed = u32::from_str_radix(field[2], 16).unwrap();
            let expected = field.get(3).copied().unwrap_or("");
            let actual = if usize::from(gen_) < list.len() {
                let id = name_id(gen_);
                let kind = name_type(gen_);
                hex(&Fixture::name(id, kind, seed))
            } else {
                // The built-in English generator, which the fallback selects.
                // SAFETY: The fixture's shared table is live for the call.
                let owner = unsafe {
                    crate::townname::openttd_rust_townname_generate(&raw const builtin, 0, seed)
                };
                // SAFETY: The generated name, released once below.
                let text = hex(unsafe { &*owner }.as_bytes());
                // SAFETY: As above.
                unsafe { crate::townname::openttd_rust_townname_destroy(owner) };
                text
            };
            assert_eq!(actual, expected, "{row}");
        }
    }
    assert_eq!((styles, samples), (5, 200));
}
