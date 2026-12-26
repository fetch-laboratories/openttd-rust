/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Every field of every descriptor against the original's own tables (`settings-oracle.txt`, from
//! `tools/oracle-capture.py setting_tables`).

use super::*;
use crate::oracle;
use crate::settings::SettingTable;
use std::borrow::Cow;

/// The text of a row's bytes.
fn text(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

/// The letter of each callback that is set, or a point.
fn callbacks(set: &[bool]) -> String {
    (set.iter().zip("ptPTHVDRL".chars()))
        .map(|(&set, letter)| if set { letter } else { '.' })
        .collect()
}

/// The fields of an integer descriptor, with whether it has a callback for a loaded text.
fn int(sd: &SettingDesc, int: &IntSettingDesc, load: bool) -> String {
    let callbacks = callbacks(&[
        int.pre_check.is_some(),
        int.post_callback.is_some(),
        int.get_title_cb.is_some(),
        int.get_help_cb.is_some(),
        int.get_value_params_cb.is_some(),
        int.get_def_cb.is_some(),
        int.get_range_cb.is_some(),
        load,
    ]);
    let record = &sd.record;
    format!(
        "{} {} {} {} {} {} {} {} {callbacks}",
        int.def,
        record.min,
        record.max,
        record.interval,
        int.str.base(),
        int.str_help.base(),
        int.str_val.base(),
        record.cat.0,
    )
}

/// The words of a descriptor.
fn words(many: &[&[u8]]) -> String {
    let quoted: Vec<String> = many
        .iter()
        .map(|one| format!(" \"{}\"", text(one)))
        .collect();
    quoted.concat()
}

/// A descriptor as the capture program prints it.
fn row(sd: &SettingDesc) -> String {
    let body = match &sd.body {
        Body::Int(body) => format!("Int {}", int(sd, body, false)),
        Body::Bool(body) => format!("Bool {}", int(sd, body, false)),
        Body::OneOfMany(body, many, load) => {
            format!("OneOfMany {}{}", int(sd, body, load.is_some()), words(many))
        }
        Body::ManyOfMany(body, many) => {
            format!("ManyOfMany {}{}", int(sd, body, false), words(many))
        }
        Body::String(string) => format!(
            "String {} {} \"{}\"",
            string.max_length,
            callbacks(&[string.pre_check.is_some(), string.post_callback.is_some()]),
            text(string.def)
        ),
        Body::List(def) => format!("List \"{}\"", text(def)),
    };
    let save = sd.save.oracle_fields();
    let (flags, startup) = (sd.record.flags.0, u8::from(sd.startup));
    format!("{} {save} {flags} {startup} {body}", text(sd.name()))
}

/// Every descriptor of every table, in order. The capture holds the rows of a Linux build with
/// a true type font.
#[cfg(target_os = "linux")]
#[test]
fn every_descriptor_matches_the_original() {
    let oracle = oracle::parse(include_str!("../settings-oracle.txt"));
    let tables: [(&str, SettingTable, usize); 19] = [
        ("company", COMPANY_SETTINGS, 9),
        ("currency", CURRENCY_SETTINGS, 5),
        ("difficulty", DIFFICULTY_SETTINGS, 22),
        ("economy", ECONOMY_SETTINGS, 30),
        ("game", GAME_SETTINGS, 37),
        ("gui", GUI_SETTINGS, 86),
        ("linkgraph", LINKGRAPH_SETTINGS, 10),
        ("locale", LOCALE_SETTINGS, 12),
        ("misc", MISC_SETTINGS, 36),
        ("multimedia", MULTIMEDIA_SETTINGS, 15),
        ("network_private", NETWORK_PRIVATE_SETTINGS, 6),
        ("network_secrets", NETWORK_SECRETS_SETTINGS, 7),
        ("network", NETWORK_SETTINGS, 27),
        ("news_display", NEWS_DISPLAY_SETTINGS, 16),
        ("old_gameopt", OLD_GAMEOPT_SETTINGS, 9),
        ("pathfinding", PATHFINDING_SETTINGS, 41),
        ("script", SCRIPT_SETTINGS, 7),
        ("window", WINDOW_SETTINGS, 3),
        ("world", WORLD_SETTINGS, 51),
    ];
    assert_eq!(oracle.len(), tables.len());
    for (name, table, rows) in tables {
        let cases = table
            .iter()
            .map(|sd| (format!("{name} {}", text(sd.name())), row(sd)));
        assert_eq!(oracle::check(&oracle, name, cases), rows, "{name}");
    }
}
