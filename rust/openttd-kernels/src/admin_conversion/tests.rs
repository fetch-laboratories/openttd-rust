/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The calls and their order are those of the original's `ScriptAdminMakeJSON` and
//! `ScriptEventAdminPort::GetObject`; the VM's answers are written out by hand.

use super::*;

/// The integer and the string that a call of the VM gives.
type Answer = (u64, &'static [u8]);

const NO_ANSWER: Answer = (0, b"");

const fn typed(r#type: u64) -> Answer {
    (r#type, b"")
}

const INTEGER: Answer = typed(0x0500_0002);
const BOOL: Answer = typed(0x0100_0008);
const NULL: Answer = typed(0x0100_0001);
const STRING: Answer = typed(0x0800_0010);
const TABLE: Answer = typed(0x0A00_0020);
const ARRAY: Answer = typed(0x0800_0040);
const CLOSURE: Answer = typed(0x0800_0100);

/// The kind, integer and string of an action.
type Call = (u8, i64, &'static [u8]);

#[expect(unsafe_code, reason = "reads the string of a fresh action")]
fn assert_call(action: AdminAction, expected: Call) {
    // SAFETY: The engine has not advanced since it returned the action.
    let bytes = unsafe { action.bytes.bytes() };
    assert_eq!((action.kind, action.value, bytes), expected);
}

/// Run a conversion to JSON: each call it makes, and the answer to it.
fn make_json(index: i64, depth: i32, script: &[(u8, i64, Answer)]) -> MakeJson {
    let mut engine = MakeJson::new(index, depth);
    let mut answer = NO_ANSWER;
    for &(kind, value, next) in script {
        assert_call(engine.advance(answer.0, answer.1), (kind, value, b""));
        answer = next;
    }
    engine
}

fn text(engine: &MakeJson) -> Option<Vec<u8>> {
    let json = engine.result.as_ref()?;
    Some(json.dump(-1).expect("UTF-8 without floats"))
}

#[test]
fn a_table_is_walked_as_the_original_walks_it() {
    let engine = make_json(
        -3,
        0,
        &[
            (GET_TYPE, -3, TABLE),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -4, (1, b"")),
            (KEY_TO_STRING, 0, (0, b"list")),
            (POP, 1, NO_ANSWER),
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, STRING),
            (GET_STRING, -1, (0, b"a\"b")),
            (POP, 2, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, INTEGER),
            (GET_INTEGER, -1, (u64::MAX, b"")),
            (POP, 2, NO_ANSWER),
            (NEXT, -2, (0, b"")),
            (POP, 1, NO_ANSWER),
            (POP, 2, NO_ANSWER),
            (NEXT, -4, (1, b"")),
            (KEY_TO_STRING, 0, (0, b"b")),
            (POP, 1, NO_ANSWER),
            (GET_TYPE, -1, BOOL),
            (GET_BOOL, -1, (1, b"")),
            (POP, 2, NO_ANSWER),
            (NEXT, -4, (1, b"")),
            (KEY_TO_STRING, 0, (0, b"list2")),
            (POP, 1, NO_ANSWER),
            (GET_TYPE, -1, NULL),
            (POP, 2, NO_ANSWER),
            (NEXT, -4, (0, b"")),
            (POP, 1, NO_ANSWER),
            (DONE, 1, NO_ANSWER),
        ],
    );
    assert_eq!(
        text(&engine).as_deref(),
        Some(&br#"{"b":true,"list":["a\"b",-1],"list2":null}"#[..])
    );
}

#[test]
fn an_unsupported_type_unwinds_every_loop() {
    let mut engine = make_json(
        -1,
        0,
        &[
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, CLOSURE),
        ],
    );
    let message = b"You tried to send an unsupported type. No data sent.";
    assert_call(engine.advance(CLOSURE.0, b""), (LOG_ERROR, 0, message));
    for (kind, value) in [(POP, 2), (POP, 1), (POP, 2), (POP, 1), (DONE, 0)] {
        assert_call(engine.advance(0, b""), (kind, value, b""));
    }
    assert!(engine.result.is_none());
}

#[test]
fn the_depth_limit_counts_nested_calls_only() {
    let message = b"Send parameters can only be nested to 25 deep. No data sent.";
    let mut engine = MakeJson::new(-1, 25);
    assert_call(engine.advance(0, b""), (LOG_ERROR, 0, message));
    assert_call(engine.advance(0, b""), (DONE, 0, b""));

    // Two arrays one after the other are at the same depth; one inside is not.
    let mut engine = make_json(
        -1,
        23,
        &[
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (0, b"")),
            (POP, 1, NO_ANSWER),
            (POP, 2, NO_ANSWER),
            (NEXT, -2, (1, b"")),
            (GET_TYPE, -1, ARRAY),
            (PUSH_NULL, 0, NO_ANSWER),
            (NEXT, -2, (1, b"")),
        ],
    );
    assert_call(engine.advance(1, b""), (LOG_ERROR, 0, message));
}

/// Every call of a conversion from JSON on a stack of `top` values.
fn get_object(text: &[u8], top: u64, expected: &[Call]) {
    let mut engine = GetObject::new(text);
    let mut answer = 0;
    for &call in expected {
        assert_call(engine.advance(answer), call);
        answer = if call.0 == GET_TOP { top } else { 0 };
    }
}

#[test]
fn an_object_is_built_in_the_order_of_its_keys() {
    get_object(
        br#"{"b":[-1,18446744073709551615,[]],"a":{"x":"y"},"c":false,"":null}"#,
        3,
        &[
            (GET_TOP, 0, b""),
            (NEW_TABLE, 0, b""),
            (PUSH_STRING, 0, b""),
            (PUSH_NULL, 0, b""),
            (RAW_SET, 0, b""),
            (PUSH_STRING, 0, b"a"),
            (NEW_TABLE, 0, b""),
            (PUSH_STRING, 0, b"x"),
            (PUSH_STRING, 0, b"y"),
            (RAW_SET, 0, b""),
            (RAW_SET, 0, b""),
            (PUSH_STRING, 0, b"b"),
            (NEW_ARRAY, 0, b""),
            (PUSH_INTEGER, -1, b""),
            (ARRAY_APPEND, 0, b""),
            (PUSH_INTEGER, -1, b""),
            (ARRAY_APPEND, 0, b""),
            (NEW_ARRAY, 0, b""),
            (ARRAY_APPEND, 0, b""),
            (RAW_SET, 0, b""),
            (PUSH_STRING, 0, b"c"),
            (PUSH_BOOL, 0, b""),
            (RAW_SET, 0, b""),
            (DONE, 0, b""),
        ],
    );
}

#[test]
fn a_float_anywhere_rewinds_the_stack() {
    get_object(
        br#"{"a":[1,2.5,3],"b":4}"#,
        7,
        &[
            (GET_TOP, 0, b""),
            (NEW_TABLE, 0, b""),
            (PUSH_STRING, 0, b"a"),
            (NEW_ARRAY, 0, b""),
            (PUSH_INTEGER, 1, b""),
            (ARRAY_APPEND, 0, b""),
            (SET_TOP, 7, b""),
            (LOG_ERROR, 0, b"Received invalid JSON data from AdminPort."),
            (PUSH_NULL, 0, b""),
            (DONE, 0, b""),
        ],
    );
}

#[test]
fn a_root_that_is_no_object_gives_null() {
    for text in [&b"[]"[..], b"1", b"null", b"{", b"", b"{\"a\":1}x"] {
        get_object(
            text,
            0,
            &[
                (
                    LOG_ERROR,
                    0,
                    b"The root element in the JSON data from AdminPort has to be an object.",
                ),
                (PUSH_NULL, 0, b""),
                (DONE, 0, b""),
            ],
        );
    }
}
