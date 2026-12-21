//! `ScriptText`'s owner and encoder against `script_text.cpp`: the encoded bytes of
//! `ParamCheck::Encode` and `_GetEncodedText`, the script log lines they write, their two
//! fatal errors, and the reference counting of a stored text.

use super::*;
use crate::company_type::CompanyID;
use crate::game_text::test_support::{GameString, bind, param};
use crate::script_log::ScriptLogType;
use crate::script_object::ObjectServices;

/// One call the recording object table saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Count {
    AddRef(usize),
    /// A release, with what the watched owner's first parameter held during it.
    Release(usize, Option<usize>),
}

static CALLS: GameState<Vec<Count>> = GameState::new(Vec::new());
/// The owner whose first parameter each release reads, or null.
static WATCHED: GameState<*const ScriptTextOwner> = GameState::new(std::ptr::null());

/// The object a text parameter at `owner`'s first index refers to.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn first_object(owner: *const ScriptTextOwner) -> Option<usize> {
    // SAFETY: The test keeps the watched owner alive; no borrow of it is live in the code
    // under test while it releases.
    match unsafe { (*owner).param.first() } {
        Some(Param::Text(reference)) => Some(reference.object as usize),
        _ => None,
    }
}

#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
extern "C" fn add_ref(object: *mut ScriptObject) {
    // SAFETY: Serialized by the test lock.
    unsafe { (*CALLS.get()).push(Count::AddRef(object as usize)) };
}

#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
extern "C" fn release(object: *mut ScriptObject) {
    // SAFETY: Serialized by the test lock.
    let watched = unsafe { *WATCHED.get() };
    let first = (!watched.is_null())
        .then(|| first_object(watched))
        .flatten();
    // SAFETY: As above.
    unsafe { (*CALLS.get()).push(Count::Release(object as usize, first)) };
}

static OBJECTS: ObjectServices = {
    let mut table = ObjectServices::TEST_TABLE;
    table.add_ref = add_ref;
    table.release = release;
    table
};

/// The calls recorded since the last take.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn take_calls() -> Vec<Count> {
    // SAFETY: Serialized by the test lock.
    unsafe { std::mem::take(&mut *CALLS.get()) }
}

/// A fake native object for a child text.
fn object(n: usize) -> *mut ScriptObject {
    std::ptr::without_provenance_mut(0x1000 * n)
}

/// A string of the fixture.
fn string(name: &'static [u8], params: Vec<StringParam>) -> GameString {
    GameString { name, params }
}

/// `GS_A` .. `GS_H`: the fixture's game strings, by index.
fn strings() -> Vec<GameString> {
    let other = |cmd| param(ParamType::OTHER, 1, cmd);
    vec![
        // 0: an integer, a raw string and a two-parameter nested string.
        string(
            b"GS_A",
            vec![
                other(b"NUM"),
                param(ParamType::RAW_STRING, 1, b"RAW_STRING"),
                param(ParamType::STRING, 2, b"STRING1"),
            ],
        ),
        // 1: one integer.
        string(b"GS_B", vec![other(b"NUM")]),
        // 2: an unused parameter, then an integer.
        string(
            b"GS_C",
            vec![param(ParamType::UNUSED, 1, b""), other(b"NUM")],
        ),
        // 3: each kind once.
        string(
            b"GS_D",
            vec![
                param(ParamType::RAW_STRING, 1, b"RAW_STRING"),
                param(ParamType::STRING, 1, b"STRING"),
                other(b"COMMA"),
            ],
        ),
        // 4: none.
        string(b"GS_E", vec![]),
        // 5: a one-parameter nested string, then an integer.
        string(
            b"GS_F",
            vec![param(ParamType::STRING, 1, b"STRING"), other(b"COMMA")],
        ),
        // 6: a three-parameter nested string.
        string(b"GS_G", vec![param(ParamType::STRING, 3, b"STRING2")]),
        // 7: two integers.
        string(b"GS_H", vec![other(b"COMMA"), other(b"NUM")]),
        // 8: a raw string.
        string(
            b"GS_I",
            vec![param(ParamType::RAW_STRING, 1, b"RAW_STRING")],
        ),
    ]
}

/// A new owner of `string`, as the native constructor makes it.
fn text(string: u32) -> *mut ScriptTextOwner {
    openttd_rust_script_text_new(string)
}

/// `_SetParam` of an integer.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn set_integer(owner: *mut ScriptTextOwner, parameter: i32, value: i64) {
    // SAFETY: The test's owner is live.
    unsafe {
        openttd_rust_script_text_grow(owner, parameter);
        openttd_rust_script_text_set_integer(owner, parameter, value);
    }
}

/// `_SetParam` of a string.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn set_string(owner: *mut ScriptTextOwner, parameter: i32, value: &[u8]) {
    // SAFETY: The test's owner is live and `value` outlives the call.
    unsafe {
        openttd_rust_script_text_grow(owner, parameter);
        openttd_rust_script_text_set_string(owner, parameter, ByteSpan::of(value));
    }
}

/// `_SetParam` of a text, whose native object is `object(n)`.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn set_text(owner: *mut ScriptTextOwner, parameter: i32, n: usize, value: *const ScriptTextOwner) {
    // SAFETY: The test's owners are live.
    unsafe {
        openttd_rust_script_text_grow(owner, parameter);
        openttd_rust_script_text_set_text(owner, parameter, object(n), value);
    }
}

/// Free owners as the native destructor does.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn free(owners: &[*mut ScriptTextOwner]) {
    for &owner in owners {
        // SAFETY: Each owner came from `text` and is freed once.
        unsafe { openttd_rust_script_text_free(owner) };
    }
}

/// The encoding of `owner`.
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn encoded(owner: *const ScriptTextOwner) -> Result<Vec<u8>, FatalError> {
    // SAFETY: The test's owner is live.
    get_encoded_text(unsafe { &*owner }).map(|encoded| encoded.as_bytes().to_vec())
}

/// The log lines of the active instance, with their levels.
fn log() -> Vec<(ScriptLogType, String)> {
    crate::script_host::log_data_snapshot()
        .into_iter()
        .map(|(text, level, _)| (level, String::from_utf8(text).unwrap()))
        .collect()
}

/// Run `f` with the fixture's strings and object table bound and an active instance whose
/// log it writes, at the given padding.
fn with_fixture(pad: i32, f: impl FnOnce()) {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::window_func::testing::take();
    crate::debug::tests::take();
    let _strings = bind(strings());
    let _objects = crate::script_object::bind_for_test(&OBJECTS);
    take_calls();
    set_pad_parameter_count(pad);
    crate::script_host::test_support::with_active_host(CompanyID::from_base(0), f);
    set_pad_parameter_count(0);
    take_calls();
}

const ENCODED: &[u8] = "\u{E000}".as_bytes();
const NUMERIC: &[u8] = "\u{E002}".as_bytes();
const STRING: &[u8] = "\u{E003}".as_bytes();
const SEPARATOR: &[u8] = b"\x1E";

/// The concatenation of `parts`.
fn bytes(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// Test 1: each parameter kind encodes as `ParamCheck::Encode` writes it: a record
/// separator, then the integer's sign-extended lower-case hex, the string as validated (a
/// tab replaced, a cut sequence at the end dropped), and a text's own string ID followed by its parameters; padding gives the
/// top-level text empty parameters of `STR_UNDEFINED`.
#[test]
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn each_parameter_kind_and_padding_encode_as_the_original() {
    with_fixture(0, || {
        let child = text(1);
        set_integer(child, 0, 0x2A);
        let parent = text(0);
        set_integer(parent, 0, -1);
        set_string(parent, 1, b"a\tb\xFF");
        set_text(parent, 2, 2, child);
        assert_eq!(
            encoded(parent),
            Ok(bytes(&[
                ENCODED,
                b"0",
                SEPARATOR,
                NUMERIC,
                b"ffffffffffffffff",
                SEPARATOR,
                STRING,
                b"a?b",
                SEPARATOR,
                ENCODED,
                b"1",
                SEPARATOR,
                NUMERIC,
                b"2a",
            ]))
        );
        assert_eq!(log(), []);

        // `Encode` validates again: a newline is allowed before it would be replaced, a tab
        // and a carriage return become spaces. The setter's `StrMakeValid` has already
        // replaced each of them with a question mark.
        let raw = text(8);
        // SAFETY: The owner is live.
        unsafe {
            openttd_rust_script_text_grow(raw, 0);
            store(raw, 0, Param::String(b"c\td\ne\r".to_vec()));
        }
        assert_eq!(
            encoded(raw),
            Ok(bytes(&[ENCODED, b"8", SEPARATOR, STRING, b"c d\ne "]))
        );
        free(&[parent, child, raw]);
    });

    with_fixture(3, || {
        let padded = text(2);
        assert_eq!(encoded(padded), Ok(bytes(&[ENCODED, b"2", SEPARATOR])));
        assert_eq!(
            log(),
            [
                (
                    ScriptLogType::LOG_WARNING,
                    "GS_C(2): Consumes STR_UNDEFINED(2)".to_owned()
                ),
                (
                    ScriptLogType::LOG_ERROR,
                    "GS_C(2): {NUM} expects an integer".to_owned()
                ),
            ]
        );
        free(&[padded]);
    });
}

/// Test 2: a parameter of the wrong kind logs an error at its level for each of the three
/// kinds; a nested text consuming more than its command declares logs the count, and the
/// reused parameter logs `Consumes` and `Invalid parameter`; one consuming fewer is filled
/// with separators.
#[test]
fn each_log_line_has_the_original_text_and_level() {
    with_fixture(0, || {
        let wrong = text(3);
        set_integer(wrong, 0, 1);
        set_integer(wrong, 1, 2);
        set_string(wrong, 2, b"x");
        assert_eq!(
            encoded(wrong),
            Ok(bytes(&[
                ENCODED, b"3", SEPARATOR, NUMERIC, b"1", SEPARATOR, NUMERIC, b"2", SEPARATOR,
                STRING, b"x",
            ]))
        );
        assert_eq!(
            log(),
            [
                (
                    ScriptLogType::LOG_ERROR,
                    "GS_D(1): {RAW_STRING} expects a raw string".to_owned()
                ),
                (
                    ScriptLogType::LOG_ERROR,
                    "GS_D(2): {STRING} expects a GSText".to_owned()
                ),
                (
                    ScriptLogType::LOG_ERROR,
                    "GS_D(3): {COMMA} expects an integer".to_owned()
                ),
            ]
        );
        free(&[wrong]);
    });

    with_fixture(0, || {
        let child = text(1);
        set_integer(child, 0, 0x2A);
        let reused = text(5);
        set_text(reused, 0, 1, child);
        assert_eq!(
            encoded(reused),
            Ok(bytes(&[
                ENCODED, b"5", SEPARATOR, ENCODED, b"1", SEPARATOR, NUMERIC, b"2a",
            ]))
        );
        let short = text(6);
        set_text(short, 0, 2, child);
        assert_eq!(
            encoded(short),
            Ok(bytes(&[
                ENCODED, b"6", SEPARATOR, ENCODED, b"1", SEPARATOR, NUMERIC, b"2a", SEPARATOR,
            ]))
        );
        assert_eq!(
            log(),
            [
                (
                    ScriptLogType::LOG_WARNING,
                    "GS_F(1): {STRING} expects 0 to be consumed, but GS_B consumes 1".to_owned()
                ),
                (
                    ScriptLogType::LOG_WARNING,
                    "GS_F(2): Consumes GS_B(1)".to_owned()
                ),
                (
                    ScriptLogType::LOG_WARNING,
                    "GS_F(2): Invalid parameter".to_owned()
                ),
                (
                    ScriptLogType::LOG_WARNING,
                    "GS_G(1): {STRING2} expects 2 to be consumed, but GS_B consumes 1".to_owned()
                ),
            ]
        );
        free(&[reused, short, child]);
    });
}

/// Test 3: a text holding itself is a circular reference, and a string with more commands
/// than parameters runs out; each is the original's fatal error, and the lines logged before
/// it stay.
#[test]
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn the_two_fatal_errors_keep_the_lines_logged_before_them() {
    with_fixture(0, || {
        let circular = text(1);
        set_text(circular, 0, 1, circular);
        assert_eq!(
            encoded(circular),
            Err(FatalError(b"GS_B: Circular reference detected".to_vec()))
        );

        let short = text(7);
        set_string(short, 0, b"s");
        assert_eq!(
            encoded(short),
            Err(FatalError(b"GS_H(2): Not enough parameters".to_vec()))
        );
        assert_eq!(
            log(),
            [(
                ScriptLogType::LOG_ERROR,
                "GS_H(1): {COMMA} expects an integer".to_owned()
            )]
        );
        free(&[short]);
        // The self-reference keeps the circular text's native object alive; its owner is
        // freed with it, after the reference is dropped here.
        // SAFETY: The owner is live.
        unsafe { openttd_rust_script_text_set_null(circular, 0) };
        free(&[circular]);
    });
}

/// Test 4: storing a text over a text takes the new reference first and releases the old one
/// after the store, with no borrow of the owner live during the release; freeing an owner
/// releases its texts in index order.
#[test]
#[expect(
    unsafe_code,
    reason = "calls the exports and reads the fixture as the native text does"
)]
fn a_stored_text_is_counted_before_the_store_and_the_old_released_after() {
    with_fixture(0, || {
        let children = [text(4), text(4), text(4)];
        let owner = text(4);
        set_text(owner, 0, 1, children[0]);
        set_integer(owner, 1, 7);
        set_text(owner, 2, 3, children[2]);
        assert_eq!(take_calls(), [Count::AddRef(0x1000), Count::AddRef(0x3000)]);

        // SAFETY: Serialized by the test lock; the owner is live until it is freed.
        unsafe { *WATCHED.get() = owner };
        set_text(owner, 0, 2, children[1]);
        assert_eq!(
            take_calls(),
            [Count::AddRef(0x2000), Count::Release(0x1000, Some(0x2000))]
        );
        // SAFETY: As above.
        unsafe { *WATCHED.get() = std::ptr::null() };

        // SAFETY: The owner is live.
        assert_eq!(unsafe { openttd_rust_script_text_param_count(owner) }, 3);
        free(&[owner]);
        assert_eq!(
            take_calls(),
            [Count::Release(0x2000, None), Count::Release(0x3000, None)]
        );
        free(&children);
    });
}

/// `text == nullptr` holds only for an input with neither part: a `RawText`'s bytes are never
/// null, even when the text is empty.
#[test]
fn only_an_input_with_neither_part_is_null() {
    let null = TextInput {
        raw: ByteSpan::EMPTY,
        owner: std::ptr::null(),
    };
    assert!(null.is_null());
    let raw = TextInput {
        raw: ByteSpan::of(b""),
        owner: std::ptr::null(),
    };
    assert!(!raw.is_null());
}
