/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The depth limit of the original's `ScriptAdminMakeJSON`, over VM answers written out by hand.
//! `src/tests/test_script_admin.cpp` and `tools/admin-conversion-comparison.py` run both
//! conversions on a live VM.

use super::*;

/// The integer and the string that a call of the VM gives.
type Answer = (u64, &'static [u8]);

const NO_ANSWER: Answer = (0, b"");

const fn typed(r#type: u64) -> Answer {
    (r#type, b"")
}

const ARRAY: Answer = typed(0x0800_0040);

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
