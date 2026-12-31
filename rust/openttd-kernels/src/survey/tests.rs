/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Expectations follow `survey.cpp`; those of the memory text are the original expression's
//! own results.

use super::*;
use crate::company_type::CompanyID;
use crate::industrytype::NativeVec;
use crate::test_kit::TestCompanies;

fn text(value: &Value) -> String {
    let text = value.dump(-1).expect("nothing here fails to dump");
    String::from_utf8(text).expect("a dump is UTF-8")
}

#[test]
fn memory_is_rounded_up_and_loses_its_high_bits() {
    for (memory, expected) in [
        (0, "0 MiB"),
        (1024, "4 MiB"),
        (64 << 20, "64 MiB"),
        ((64 << 20) + 1024, "128 MiB"),
        (512 << 20, "512 MiB"),
        ((512 << 20) + 1024, "1 GiB"),
        (16_751_108_096, "16 GiB"),
        (4 << 40, "0 MiB"),
        ((4 << 40) + (100 << 20), "128 MiB"),
        (u64::MAX, "0 MiB"),
    ] {
        assert_eq!(survey_memory_to_text(memory), expected, "{memory}");
    }
}

#[test]
fn the_compiler_has_a_name_a_version_of_three_numbers_and_its_line() {
    let mut survey = Value::Null;
    survey_compiler(&mut survey);
    let member = |key| std::str::from_utf8(survey.at(key).string()).expect("UTF-8");
    let (name, version, extra) = (member("name"), member("version"), member("extra"));
    assert_eq!(name, "rustc");
    let numbers: Vec<_> = version.split('.').map(str::parse::<u32>).collect();
    assert!(numbers.len() == 3 && numbers.iter().all(Result::is_ok));
    assert!(extra.starts_with(&format!("{name} {version}")));
}

#[test]
fn a_human_company_has_every_vehicle_type_and_infrastructure_count() {
    let mut companies = TestCompanies::new();
    let c = companies.add(CompanyID::from_base(3), |c| {
        for (r#type, count) in c.group_all.iter_mut().zip([5, 6, 7, 65535]) {
            r#type.num_vehicle = count;
        }
        c.infrastructure.rail[0] = 10;
        c.infrastructure.rail[1] = u32::MAX;
        c.infrastructure.signal = 11;
        c.infrastructure.water = 12;
        c.infrastructure.station = 13;
        c.infrastructure.airport = 14;
    });
    let mut survey = Value::Null;
    survey_company(&mut survey, c, std::ptr::null());
    assert_eq!(
        text(&survey),
        concat!(
            r#"{"infrastructure":{"airport":14,"rail":9,"road":0,"signal":11,"station":13,"#,
            r#""tram":0,"water":12},"type":"human","#,
            r#""vehicles":{"aircraft":65535,"roadveh":6,"ship":7,"train":5}}"#,
        )
    );
}

#[test]
fn dates_are_padded_and_count_months_from_one() {
    assert_eq!(format_date(1950, 0, 1, 0), "1950-01-01 (0)");
    assert_eq!(format_date(7, 11, 31, 73), "0007-12-31 (73)");
    assert_eq!(format_date(5_000_000, 8, 9, 5), "5000000-09-09 (5)");
}

#[test]
fn a_grf_shows_its_id_in_file_order() {
    let mut config = GRFConfig::new(NativeVec::new());
    config.ident.grfid = 0x0403_0201;
    config.ident.md5sum = std::array::from_fn(|i| 0xF8_u8.wrapping_add(i.to_le_bytes()[0]));
    config.status = GRFStatus::GCS_NOT_FOUND;
    config.palette = 0x1D;
    config.flags.set(GRFConfigFlag::Static);
    config.param.push(0);
    config.param.push(u32::MAX);
    let mut survey = Value::Null;
    survey_grf(&mut survey, &config);
    assert_eq!(
        text(&survey),
        concat!(
            r#"{"01020304":{"blitter":"32bpp","is_static":true,"#,
            r#""md5sum":"F8F9FAFBFCFDFEFF0001020304050607","palette":"any","#,
            r#""parameters":[0,4294967295],"status":"not found"}}"#,
        )
    );
}

/// Plugins of a platform share an array, in the order of the list; without plugins the value
/// stays null.
#[test]
fn plugins_are_listed_by_platform_with_the_text_of_their_state() {
    let mut survey = Value::Null;
    survey_plugins(&mut survey);
    assert_eq!(text(&survey), "null");

    let bytes = |text: &str| NativeVec::from_vec(text.into());
    let states = [
        State::RUNNING,
        State::FAILED,
        State::PLATFORM_NOT_RUNNING,
        State::UNLOADED,
        State::DUPLICATE,
        State::UNSUPPORTED_API,
        State::INVALID_SIGNATURE,
        State::UNLISTED,
    ];
    for (index, state) in states.into_iter().enumerate() {
        let plugin = SocialIntegrationPlugin {
            basepath: bytes(&format!("{index}.so")),
            social_platform: bytes(if index == 1 { "Steam" } else { "Discord" }),
            name: bytes("A name"),
            version: bytes("1.2"),
            state,
        };
        survey_plugin(&mut survey, &plugin);
    }
    let plugin = |index: usize, state: &str| {
        format!(r#"{{"basepath":"{index}.so","name":"A name","state":"{state}","version":"1.2"}}"#)
    };
    let discord = [
        plugin(0, "running"),
        plugin(2, "platform_not_running"),
        plugin(3, "unloaded"),
        plugin(4, "duplicate"),
        plugin(5, "unsupported_api"),
        plugin(6, "invalid_signature"),
        plugin(7, "running"),
    ]
    .join(",");
    let steam = plugin(1, "failed");
    assert_eq!(
        text(&survey),
        format!(r#"{{"Discord":[{discord}],"Steam":[{steam}]}}"#)
    );
}

/// The keys and types alone: a failure shows no value of this machine.
#[test]
fn the_system_has_a_name_a_version_its_memory_and_its_processors() {
    let mut survey = Value::Null;
    survey_os(&mut survey);
    let Value::Object(members) = &survey else {
        panic!("no object");
    };
    let mut expected = vec!["hardware_concurrency", "memory", "os", "release"];
    if cfg!(unix) {
        expected.insert(1, "machine");
        expected.push("version");
    }
    let keys: Vec<_> = members
        .keys()
        .map(|key| String::from_utf8_lossy(key))
        .collect();
    assert_eq!(keys, expected);
    for (key, member) in members {
        let filled = match &**member {
            Value::String(text) => !text.is_empty(),
            Value::NumberUnsigned(number) => key == b"hardware_concurrency" && *number != 0,
            _ => false,
        };
        assert!(filled, "{}", String::from_utf8_lossy(key));
    }
}
