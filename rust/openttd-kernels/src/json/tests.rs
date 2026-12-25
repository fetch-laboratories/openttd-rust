/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Every expected text, refusal and message below is the bundled library's own output for the
//! same input.

use super::{DumpError, Value, parse};

fn compact(text: &[u8]) -> Option<Vec<u8>> {
    parse(text).map(|value| value.dump(-1).expect("a parsed text is UTF-8"))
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
    accepts(&[
        (b"-0.0", b"-0.0"),
        (b"1e5", b"100000.0"),
        (b"1e-400", b"0.0"),
        (b"18446744073709551616", b"1.8446744073709552e+19"),
        (b"-9223372036854775809", b"-9.223372036854776e+18"),
    ]);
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
        (br#"{"a":1,"b":2,"a":{"c":3}}"#, br#"{"a":{"c":3},"b":2}"#),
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

/// The library's text of a number.
fn float(value: f64) -> String {
    let mut out = Vec::new();
    super::dtoa::dump_float(&mut out, value);
    String::from_utf8(out).expect("ASCII")
}

/// The last eight have more digits than they need, or not the nearest ones: a shortest
/// conversion writes them another way.
#[test]
fn a_float_has_the_digits_and_the_layout_of_the_library() {
    for (value, expected) in [
        (0.0, "0.0"),
        (-0.0, "-0.0"),
        (f64::NAN, "null"),
        (f64::NEG_INFINITY, "null"),
        (5e-324, "5e-324"),
        (2.225_073_858_507_201e-308, "2.225073858507201e-308"),
        (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
        (f64::MAX, "1.7976931348623157e+308"),
        (f64::MIN, "-1.7976931348623157e+308"),
        (9_007_199_254_740_991.0, "9.007199254740991e+15"),
        (9_007_199_254_740_992.0, "9.007199254740992e+15"),
        (9_007_199_254_740_994.0, "9.007199254740994e+15"),
        (1.0, "1.0"),
        (-1.5, "-1.5"),
        (100.0, "100.0"),
        (123.456, "123.456"),
        (0.1, "0.1"),
        (0.300_000_000_000_000_04, "0.30000000000000004"),
        (1e14, "100000000000000.0"),
        (123_456_789_012_345.6, "123456789012345.6"),
        (999_999_999_999_999.0, "999999999999999.0"),
        (1e15, "1e+15"),
        (1_234_567_890_123_456.0, "1.234567890123456e+15"),
        (0.0001, "0.0001"),
        (0.000_123_45, "0.00012345"),
        (0.000_012_34, "1.234e-05"),
        (1e-5, "1e-05"),
        (1e-9, "1e-09"),
        (1e-10, "1e-10"),
        (1e99, "1e+99"),
        (1e100, "1e+100"),
        (1.5e-99, "1.5e-99"),
        (1.5e-100, "1.5e-100"),
        (1e23, "9.999999999999999e+22"),
        (4.175_205_059_483_5e78, "4.1752050594835004e+78"),
        (-3.424_041_382_877_281_5e49, "-3.4240413828772816e+49"),
        (1_464_133_269_587_403.8, "1.4641332695874037e+15"),
        (-2.417_726_253_523_333_5e-299, "-2.4177262535233334e-299"),
        (-1.178_984_812_141_626e-200, "-1.1789848121416259e-200"),
        (-7.119_565_029_986_926e16, "-7.1195650299869264e+16"),
        (-1.205_818_704_780_784e-18, "-1.2058187047807841e-18"),
    ] {
        assert_eq!(float(value), expected);
    }
}

/// The SHA-512 digest of the library's texts, a line each, of 200,000 numbers: each binary
/// exponent with the significands 0, 1 and all ones, random bit patterns, and short decimals.
#[test]
fn many_floats_have_the_text_of_the_library() {
    /// `10^n`, each exact.
    const POWERS: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    let mut state = 0_u64;
    // SplitMix64.
    let mut random = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut texts = String::new();
    let mut add = |value: f64| {
        texts.push_str(&float(value));
        texts.push('\n');
    };
    for exponent in 0..2047_u64 {
        for significand in [0, 1, (1 << 52) - 1] {
            add(f64::from_bits(exponent << 52 | significand));
        }
    }
    for _ in 0..150_000 {
        add(f64::from_bits(random()));
    }
    for _ in 0..43_859 {
        let bits = random();
        let digits = u32::try_from(bits % 1_000_000_000).expect("nine digits");
        let power = usize::try_from((bits >> 32) % 23).expect("an index");
        add(f64::from(digits) / POWERS[power]);
    }
    assert_eq!(
        crate::byte_strings::array_as_hex(&openttd_crypto::sha512(texts.as_bytes())),
        b"BBE11AC2916D284D6ED8CCD42CDCE4EC65E481CD60A158417C9315EC70DBEC67\
          375E592E126B610877736C87B8FA7F1A2ECD173F519B87E7C65DAA0994D920DF"
    );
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
