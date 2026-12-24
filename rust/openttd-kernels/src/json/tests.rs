/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Every expected text, refusal and message below is the bundled library's own output for the
//! same input.

use super::{DumpError, Value, parse};

fn compact(text: &[u8]) -> Option<Vec<u8>> {
    parse(text).map(|value| value.dump(-1).expect("no text here holds a float"))
}

fn accepts(cases: &[(&[u8], &[u8])]) {
    for &(text, expected) in cases {
        assert_eq!(
            compact(text).as_deref(),
            Some(expected),
            "{}",
            text.escape_ascii()
        );
    }
}

fn refuses(cases: &[&[u8]]) {
    for text in cases {
        assert!(parse(text).is_none(), "{}", text.escape_ascii());
    }
}

#[test]
fn parse_ends_the_input_where_the_library_does() {
    accepts(&[
        (b"\xEF\xBB\xBF[1]", b"[1]"),
        (b"[1]\0any\xFF", b"[1]"),
        (b" [ 1 ,\t2\r] \n", b"[1,2]"),
    ]);
    refuses(&[
        b"\xEF\xBB[1]",
        b"\xEF\xBB\xBF",
        b"\0[1]",
        b"[1,\0]",
        b"",
        b" \t\r\n",
        b"[1]x",
        b"[1] [2]",
        b"/*x*/1",
        b"\x0C1",
        b"\xC2\xA01",
    ]);
}

#[test]
fn parse_refuses_malformed_containers_and_literals() {
    refuses(&[
        b"[1,]",
        b"[,1]",
        b"{\"a\":1,}",
        b"{\"a\"}",
        b"{\"a\":}",
        b"{1:2}",
        b"{,}",
        b"[",
        b"[1",
        b"{\"a\":1",
        b"]",
        b"[1}",
        b"{\"a\":1]",
        b"NaN",
        b"TRUE",
        b"tru",
        b"truex",
        b"nul",
    ]);
    accepts(&[(b"null", b"null"), (b"true", b"true"), (b"false", b"false")]);
}

#[test]
fn parse_picks_the_number_type() {
    accepts(&[
        (b"0", b"0"),
        (b"-0", b"0"),
        (b"-12", b"-12"),
        (b"18446744073709551615", b"18446744073709551615"),
        (b"-9223372036854775808", b"-9223372036854775808"),
    ]);
    refuses(&[
        b"01", b"-01", b"+1", b".5", b"1.", b"-", b"1e", b"1e+", b"-a", b"0x10", b"1E+400",
        b"-1e400",
    ]);
    assert!(matches!(parse(b"-0"), Some(Value::NumberInteger(0))));
    assert!(matches!(
        parse(b"9223372036854775808"),
        Some(Value::NumberUnsigned(9_223_372_036_854_775_808))
    ));
    for (text, expected) in [
        (&b"-0.0"[..], -0.0),
        (b"1e5", 100_000.0),
        (b"1e-400", 0.0),
        (b"18446744073709551616", 18_446_744_073_709_551_616.0),
        (b"-9223372036854775809", -9_223_372_036_854_775_808.0),
    ] {
        let value = parse(text);
        let Some(Value::NumberFloat(number)) = &value else {
            panic!("{} is a float", text.escape_ascii());
        };
        assert_eq!(number.to_bits(), f64::to_bits(expected));
    }
}

#[test]
fn parse_reads_strings_as_the_library_does() {
    accepts(&[
        (br#""\ud83d\uDE00""#, "\"\u{1F600}\"".as_bytes()),
        (br#""\u00e9\u20AC""#, "\"\u{E9}\u{20AC}\"".as_bytes()),
        (br#""\u0000\u0001\u001F""#, br#""\u0000\u0001\u001f""#),
        (br#""\b\t\n\f\r\"\\""#, br#""\b\t\n\f\r\"\\""#),
        (b"\"\x7F\\/\"", b"\"\x7F/\""),
    ]);
    refuses(&[
        b"\"\xFF\"",
        b"\"\xC0\xAF\"",
        b"\"\xED\xA0\x80\"",
        b"\"\xF4\x90\x80\x80\"",
        b"\"\xC3\"",
        br#""\ud800""#,
        br#""\udc00""#,
        br#""\ud800\u0041""#,
        br#""\ud800x""#,
        br#""\x""#,
        br#""\u12g4""#,
        br#""\u123""#,
        b"\"\x01\"",
        b"\"\t\"",
        b"\"a\0b\"",
        b"\"abc",
        b"\"abc\\",
    ]);
}

#[test]
fn members_are_ordered_by_bytes_and_the_last_repeat_stays() {
    accepts(&[
        (
            br#"{"a":1,"b":2,"a":{"c":3}}"#,
            br#"{"a":{"c":3},"b":2}"#,
        ),
        (br#"{"a":{"c":3},"a":null}"#, br#"{"a":null}"#),
        (
            "{\"b\":1,\"B\":2,\"\u{E9}\":3,\"a\":4,\"\":5}".as_bytes(),
            "{\"\":5,\"B\":2,\"a\":4,\"b\":1,\"\u{E9}\":3}".as_bytes(),
        ),
    ]);
}

#[test]
fn dump_indents_every_element_and_no_empty_container() {
    let value = parse(br#"{"a":[],"b":{},"c":[1,[2,{"d":"x"}],"y"]}"#).expect("a valid text");
    let expected = r#"{
    "a": [],
    "b": {},
    "c": [
        1,
        [
            2,
            {
                "d": "x"
            }
        ],
        "y"
    ]
}"#;
    assert_eq!(value.dump(4).as_deref(), Ok(expected.as_bytes()));
}

#[test]
fn dump_refuses_invalid_utf8_in_values_and_keys() {
    let invalid = |index, byte| DumpError::InvalidUtf8 { index, byte };
    let incomplete = |last| DumpError::IncompleteUtf8 { last };
    for (text, expected) in [
        (&b"\xFF"[..], invalid(0, 0xFF)),
        (b"a\x80", invalid(1, 0x80)),
        (b"\xC0\xAF", invalid(0, 0xC0)),
        (b"ab\xC3(", invalid(3, 0x28)),
        (b"\xE0\x80\x80", invalid(1, 0x80)),
        (b"\xE2\x82(", invalid(2, 0x28)),
        (b"\xED\xA0\x80", invalid(1, 0xA0)),
        (b"\xF4\x90\x80\x80", invalid(1, 0x90)),
        (b"\xC3", incomplete(0xC3)),
        (b"\xF0\x9F\x98", incomplete(0x98)),
    ] {
        assert_eq!(Value::String(text.to_vec()).dump(-1), Err(expected));
        let mut object = Value::Null;
        assert!(object.member(text).is_some());
        assert_eq!(object.dump(4), Err(expected));
    }
    assert_eq!(
        invalid(3, 0x28).to_string(),
        "[json.exception.type_error.316] invalid UTF-8 byte at index 3: 0x28"
    );
    assert_eq!(
        incomplete(0xC3).to_string(),
        "[json.exception.type_error.316] incomplete UTF-8 string; last byte: 0xC3"
    );
}

#[test]
fn dump_refuses_a_float() {
    let value = parse(b"[1.5]").expect("a valid text");
    assert_eq!(value.dump(-1), Err(DumpError::Float));
}

#[test]
fn nesting_has_no_limit_when_parsing_and_dropping() {
    const DEPTH: usize = 100_000;
    let arrays = [vec![b'['; DEPTH], vec![b']'; DEPTH]].concat();
    assert!(parse(&arrays).is_some());
    let objects = [br#"{"a":"#.repeat(DEPTH), b"1".to_vec(), vec![b'}'; DEPTH]].concat();
    assert!(parse(&objects).is_some());
    // What was read before an error goes the same way.
    assert!(parse(&arrays[..DEPTH]).is_none());
}

#[test]
fn a_member_stays_in_place_while_its_object_grows() {
    let mut value = Value::Null;
    let first = std::ptr::from_mut(value.member(b"m").expect("null becomes an object"));
    for key in 0..=u8::MAX {
        assert!(value.member(&[key, key]).is_some());
    }
    let again = std::ptr::from_mut(value.member(b"m").expect("an object"));
    assert_eq!(first, again);
}

#[test]
fn only_null_becomes_a_container() {
    let mut value = Value::String(b"crashed".to_vec());
    assert!(value.member(b"a").is_none());
    assert!(value.push_back(Value::Null).is_none());
    let mut value = Value::Null;
    assert!(value.push_back(Value::Boolean(true)).is_some());
    assert!(value.member(b"a").is_none());
    assert_eq!(value.dump(-1).as_deref(), Ok(&b"[true]"[..]));
}
