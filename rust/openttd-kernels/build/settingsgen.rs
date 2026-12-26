/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The setting tables of `src/table/settings/*.ini` as Rust statics, which `table/settings.rs`
//! includes. The original's `settingsgen` makes C++ of the same files.
//!
//! A row's section names its kind, and the row's keys, or else those of `[defaults]`, its
//! fields. Of `[templates]` only the record that holds the members is read, and `[validation]`
//! names the kinds whose maximum must fit the variable. The word lists come from the preambles.
//! Constants, variables and strings keep their names; [`LAMBDAS`] gives the Rust form of each
//! C++ lambda. A row kind, key, condition or expression that is not known here is an error.

use openttd_core::ini_load::{IniGroupType, IniReader, IniRecords};
use std::fmt::Write as _;
use std::path::Path;

/// The C++ lambdas of the rows with their closures over the functions of `settings_table.rs`.
const LAMBDAS: [(&str, &str); 36] = [
    (
        "[](auto &sd) { return GetDefaultServiceInterval(sd, VEH_AIRCRAFT); }",
        "|sd| get_default_service_interval(sd, VehicleType::VEH_AIRCRAFT)",
    ),
    (
        "[](auto &sd) { return GetDefaultServiceInterval(sd, VEH_ROAD); }",
        "|sd| get_default_service_interval(sd, VehicleType::VEH_ROAD)",
    ),
    (
        "[](auto &sd) { return GetDefaultServiceInterval(sd, VEH_SHIP); }",
        "|sd| get_default_service_interval(sd, VehicleType::VEH_SHIP)",
    ),
    (
        "[](auto &sd) { return GetDefaultServiceInterval(sd, VEH_TRAIN); }",
        "|sd| get_default_service_interval(sd, VehicleType::VEH_TRAIN)",
    ),
    (
        "[](auto new_value) { InvalidateWindowClassesData(WC_TOWN_VIEW, new_value); }",
        "|new_value| invalidate_window_classes_data(WindowClass::WC_TOWN_VIEW, new_value, false)",
    ),
    (
        "[](auto new_value) { UpdateServiceInterval(VEH_AIRCRAFT, new_value); }",
        "|new_value| update_service_interval(VehicleType::VEH_AIRCRAFT, new_value)",
    ),
    (
        "[](auto new_value) { UpdateServiceInterval(VEH_ROAD, new_value); }",
        "|new_value| update_service_interval(VehicleType::VEH_ROAD, new_value)",
    ),
    (
        "[](auto new_value) { UpdateServiceInterval(VEH_SHIP, new_value); }",
        "|new_value| update_service_interval(VehicleType::VEH_SHIP, new_value)",
    ),
    (
        "[](auto new_value) { UpdateServiceInterval(VEH_TRAIN, new_value); }",
        "|new_value| update_service_interval(VehicleType::VEH_TRAIN, new_value)",
    ),
    (
        "[](auto) { ChangeNetworkRestartTime(false); }",
        "|_| change_network_restart_time(false)",
    ),
    (
        "[](auto) { CloseWindowByClass(WC_BUILD_SIGNAL); }",
        "|_| close_window_by_class(WindowClass::WC_BUILD_SIGNAL, 0)",
    ),
    (
        "[](auto) { CloseWindowById(WC_SELECT_STATION, 0); }",
        "|_| close_window_by_id(WindowClass::WC_SELECT_STATION, WindowNumber::from_base(0), true, 0)",
    ),
    (
        "[](auto) { DebugReconsiderSendRemoteMessages(); }",
        "|_| debug_reconsider_send_remote_messages()",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_COMPANY_INFRASTRUCTURE); }",
        "|_| invalidate_window_classes_data(WindowClass::WC_COMPANY_INFRASTRUCTURE, 0, false)",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_GAME_OPTIONS); InvalidateWindowClassesData(WC_SCRIPT_DEBUG); InvalidateWindowClassesData(WC_SCRIPT_SETTINGS); }",
        "|_| { invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 0, false); invalidate_window_classes_data(WindowClass::WC_SCRIPT_DEBUG, 0, false); invalidate_window_classes_data(WindowClass::WC_SCRIPT_SETTINGS, 0, false); }",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_INDUSTRY_VIEW); }",
        "|_| invalidate_window_classes_data(WindowClass::WC_INDUSTRY_VIEW, 0, false)",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_SMALLMAP, 2); }",
        "|_| invalidate_window_classes_data(WindowClass::WC_SMALLMAP, 2, false)",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_TOWN_AUTHORITY); }",
        "|_| invalidate_window_classes_data(WindowClass::WC_TOWN_AUTHORITY, 0, false)",
    ),
    (
        "[](auto) { InvalidateWindowClassesData(WC_VEHICLE_TIMETABLE, VIWD_MODIFY_ORDERS); }",
        "|_| invalidate_window_classes_data(WindowClass::WC_VEHICLE_TIMETABLE, VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(), false)",
    ),
    (
        "[](auto) { InvalidateWindowData(WC_BUILD_INDUSTRY, 0); }",
        "|_| invalidate_window_data(WindowClass::WC_BUILD_INDUSTRY, WindowNumber::from_base(0), 0, false)",
    ),
    (
        "[](auto) { InvalidateWindowData(WC_BUILD_SIGNAL, 0); }",
        "|_| invalidate_window_data(WindowClass::WC_BUILD_SIGNAL, WindowNumber::from_base(0), 0, false)",
    ),
    (
        "[](auto) { MarkWholeScreenDirty(); }",
        "|_| mark_whole_screen_dirty()",
    ),
    (
        "[](auto) { NetworkServerUpdateGameInfo(); }",
        "|_| network_server_update_game_info()",
    ),
    (
        "[](auto) { NetworkUpdateServerGameType(); }",
        "|_| network_update_server_game_type()",
    ),
    (
        "[](auto) { SetWindowClassesDirty(WC_VEHICLE_ORDERS); }",
        "|_| set_window_classes_dirty(WindowClass::WC_VEHICLE_ORDERS)",
    ),
    (
        "[](auto) { SetWindowDirty(WC_STATUS_BAR, 0); }",
        "|_| set_window_dirty(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0))",
    ),
    (
        "[](auto) { SetupWidgetDimensions(); ReInitAllWindows(true); }",
        "|_| { setup_widget_dimensions(); reinit_all_windows(true); }",
    ),
    (
        "[](auto) { UpdateAllTownVirtCoords(); }",
        "|_| update_all_town_virt_coords(shared())",
    ),
    (
        "[](auto) { UpdateClientConfigValues(); }",
        "|_| update_client_config_values()",
    ),
    (
        "[](auto &new_value) { new_value = (new_value + LOAN_INTERVAL / 2) / LOAN_INTERVAL * LOAN_INTERVAL; return true; }",
        "|new_value| { *new_value = (*new_value + economy_type::LOAN_INTERVAL / 2) / economy_type::LOAN_INTERVAL * economy_type::LOAN_INTERVAL; true }",
    ),
    (
        "[](auto &new_value) { return CanUpdateServiceInterval(VEH_AIRCRAFT, new_value); }",
        "|new_value| can_update_service_interval(VehicleType::VEH_AIRCRAFT, *new_value)",
    ),
    (
        "[](auto &new_value) { return CanUpdateServiceInterval(VEH_ROAD, new_value); }",
        "|new_value| can_update_service_interval(VehicleType::VEH_ROAD, *new_value)",
    ),
    (
        "[](auto &new_value) { return CanUpdateServiceInterval(VEH_SHIP, new_value); }",
        "|new_value| can_update_service_interval(VehicleType::VEH_SHIP, *new_value)",
    ),
    (
        "[](auto &new_value) { return CanUpdateServiceInterval(VEH_TRAIN, new_value); }",
        "|new_value| can_update_service_interval(VehicleType::VEH_TRAIN, *new_value)",
    ),
    (
        "[](auto) { return _game_mode == GM_MENU || _settings_game.economy.timekeeping_units == 1; }",
        "|_| game_mode() == GameMode::GM_MENU || settings_game().economy.timekeeping_units.get() == TimekeepingUnits::TKU_WALLCLOCK",
    ),
    ("[](auto) { return false; }", "|_| false"),
];

/// The record behind a global whose members the rows name.
const GLOBAL_RECORDS: [(&str, &str); 3] = [
    ("_fcsettings", "FontCacheSettings"),
    ("_old_vds", "VehicleDefaultSettings"),
    ("_settings_client", "ClientSettings"),
];

/// Every key a row or `[defaults]` may hold. `sdt_cmd` and `sle_cmd` are in no template.
const KEYS: &str = " cat def def_cb extra flags from full help_cb if ifdef ifndef interval length load max min name post_cb pre_cb range_cb sdt_cmd sle_cmd startup str str_cb strhelp strval to type val_cb var ";

/// One group of a file.
struct Group {
    name: String,
    items: Vec<(String, Option<String>)>,
}

/// The groups of a file and the errors the reader reports.
#[derive(Default)]
struct Ini {
    groups: Vec<Group>,
    errors: Vec<String>,
}

impl IniRecords for Ini {
    fn create_group(&mut self, name: &[u8], _comment: Vec<u8>) -> IniGroupType {
        let name = String::from_utf8_lossy(name).into_owned();
        let sequence = name == "pre-amble" || name == "post-amble";
        self.groups.push(Group {
            name,
            items: Vec::new(),
        });
        if sequence {
            IniGroupType::IGT_SEQUENCE
        } else {
            IniGroupType::IGT_VARIABLES
        }
    }
    fn create_item(&mut self, name: &[u8], _comment: Vec<u8>, value: Option<Vec<u8>>) {
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if let Some(group) = self.groups.last_mut() {
            group.items.push((text(name), value.as_deref().map(text)));
        }
    }
    fn report_file_error(&mut self, message: &[u8]) {
        self.errors
            .push(String::from_utf8_lossy(message).into_owned());
    }
}

impl Group {
    fn get(&self, key: &str) -> Option<&str> {
        let (_, value) = self.items.iter().find(|(name, _)| name == key)?;
        Some(value.as_deref().unwrap_or(""))
    }
}

/// A row with the file's defaults behind it.
struct Row<'a> {
    row: &'a Group,
    defaults: &'a Group,
}

impl Row<'_> {
    /// The value of a key that the row's kind needs.
    fn get(&self, key: &str) -> Result<&str, String> {
        self.row
            .get(key)
            .or_else(|| self.defaults.get(key))
            .ok_or_else(|| format!("no `{key}`"))
    }

    /// The `cfg` of the row's condition, or none for a row no supported target has. `dedicated`
    /// is the C++ build's `DEDICATED`.
    fn condition(&self, dedicated: bool) -> Result<Option<&'static str>, String> {
        if self.row.get("if").is_some() {
            return Err("an `if` condition".to_owned());
        }
        let (defined, name) = match (self.row.get("ifdef"), self.row.get("ifndef")) {
            (None, None) => return Ok(Some("")),
            (Some(name), None) => (true, name),
            (None, Some(name)) => (false, name),
            _ => return Err("two conditions".to_owned()),
        };
        let known = |present: bool| Ok((present == defined).then_some(""));
        match (name, defined) {
            ("UNIX", true) => Ok(Some("#[cfg(unix)]\n")),
            ("UNIX", false) => Ok(Some("#[cfg(not(unix))]\n")),
            // `defined(WITH_FREETYPE) || defined(_WIN32)` in `settings_table.cpp`.
            ("HAS_TRUETYPE_FONT", true) => {
                Ok(Some("#[cfg(any(feature = \"freetype\", windows))]\n"))
            }
            ("DEDICATED", _) => known(dedicated),
            // macOS is no target (docs/adr/0044-supported-targets-no-releases.md).
            ("WITH_COCOA" | "__APPLE__", _) => known(false),
            ("WITHOUT_COCOA", _) => known(true),
            _ => Err(format!("the condition `{name}`")),
        }
    }

    /// `Some(callback)`: a lambda's closure, or the function of the callback's name.
    fn callback(&self, key: &str) -> Result<String, String> {
        let text = self.get(key)?;
        if text == "nullptr" {
            return Ok("None".to_owned());
        }
        if text.starts_with('[') {
            let (_, closure) = LAMBDAS
                .iter()
                .find(|(lambda, _)| *lambda == text)
                .ok_or_else(|| format!("the lambda `{text}`"))?;
            return Ok(format!("Some({closure})"));
        }
        identifier(text)?;
        Ok(format!("Some({})", snake_case(text)))
    }

    /// `SettingFlags({$flags})`.
    fn flags(&self) -> Result<String, String> {
        let flags = self.get("flags")?;
        let mut elements = String::new();
        for flag in flags
            .split(',')
            .map(str::trim)
            .filter(|flag| !flag.is_empty())
        {
            let name = flag
                .strip_prefix("SettingFlag::")
                .ok_or_else(|| format!("the flag `{flag}`"))?;
            identifier(name)?;
            write!(elements, "SettingFlag::{name}, ").expect("writing to a String is infallible");
        }
        Ok(format!("SettingFlags::new(&[{elements}])"))
    }

    /// The word list `full` of the preambles.
    fn words(&self) -> Result<String, String> {
        let name = self.get("full")?;
        identifier(name)?;
        Ok(name.trim_start_matches('_').to_uppercase())
    }

    /// `str`, `strhelp` or `strval`.
    fn string_id(&self, key: &str) -> Result<String, String> {
        let name = self.get(key)?;
        identifier(name)?;
        Ok(format!("strings::{name}"))
    }

    /// The variable's place: a member of `base`, or a global or a member of one.
    fn place(&self, kind: &str, base: &str) -> Result<String, String> {
        let var = self.get("var")?;
        let (path, index) = match var.split_once('[') {
            Some((path, rest)) => (
                path,
                rest.strip_suffix(']')
                    .filter(|index| index.parse::<u8>().is_ok())
                    .ok_or_else(|| format!("the variable `{var}`"))?,
            ),
            None => (var, ""),
        };
        let index = if index.is_empty() {
            String::new()
        } else {
            format!("[{index}]")
        };
        for part in path.split('.').flat_map(|part| part.split("::")) {
            identifier(part)?;
        }
        // `economy.type`.
        let path = &path.replace(".type", ".r#type");
        if kind.starts_with("SDTC_") {
            return Ok(format!(
                "global!(SETTINGS_CLIENT: ClientSettings, {path} {index})"
            ));
        }
        if kind.starts_with("SDT_") {
            // The fork groups the limits in a record of their own, and copies the link graph's
            // settings as a whole.
            if base == "GameSettings" {
                if let Some(limit) = path.strip_prefix("construction.")
                    && (limit.ends_with("_per_64k_frames") || limit.ends_with("_frame_burst"))
                {
                    return Ok(format!(
                        "member!(GameSettings, construction.limits.{limit})"
                    ));
                }
                if let Some(member) = path.strip_prefix("linkgraph.") {
                    return Ok(format!(
                        "member!(GameSettings, linkgraph: LinkGraphSettings, {member})"
                    ));
                }
            }
            return Ok(format!("member!({base}, {path} {index})"));
        }
        let (global, member) = path.split_once('.').unwrap_or((path, ""));
        let name = snake_case(&global.replace("::", "_"))
            .trim_start_matches('_')
            .to_uppercase();
        if member.is_empty() {
            return Ok(format!("global!({name} {index})"));
        }
        let (_, record) = GLOBAL_RECORDS
            .iter()
            .find(|(known, _)| *known == global)
            .ok_or_else(|| format!("the record of `{global}`"))?;
        Ok(format!("global!({name}: {record}, {member} {index})"))
    }
}

/// Check that `text` is one identifier.
fn identifier(text: &str) -> Result<(), String> {
    let first = text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if first && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(());
    }
    Err(format!("the name `{text}`"))
}

/// A C++ function's name in Rust: `UpdateNewGRFConfigPalette` is `update_newgrf_config_palette`.
fn snake_case(name: &str) -> String {
    let name = name
        .replace("NewGRF", "Newgrf")
        .replace("AIs", "Ais")
        .replace("v_", "V");
    let mut snake = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !snake.is_empty() && !snake.ends_with('_') {
            snake.push('_');
        }
        snake.push(c.to_ascii_lowercase());
    }
    snake
}

/// A C++ integer expression over the constants of `table/settings.rs`, each an `i64` there:
/// `A::B` is `A_B`, and a flag set in braces is `flag_set(&[...])`.
fn expression(text: &str) -> Result<String, String> {
    // `(a | b)` as a whole needs no parentheses.
    let text = text
        .strip_prefix("(1 << ")
        .and_then(|rest| rest.strip_suffix(")"))
        .filter(|rest| !rest.contains(['(', ')']))
        .map_or(text, |_| &text[1..text.len() - 1]);
    if let Some(elements) = text
        .strip_prefix("StationFacilities({")
        .and_then(|rest| rest.strip_suffix("})"))
    {
        return Ok(format!("flag_set(&[{}])", expression(elements)?));
    }
    let known = |c: char| c.is_ascii_alphanumeric() || " _:()+-*/|<,".contains(c);
    if text.is_empty() || !text.chars().all(known) {
        return Err(format!("the expression `{text}`"));
    }
    // The factors 0 and 1, which only line a row up with its neighbours.
    let text = match text.split_once(" * ") {
        Some(("0", _)) => "0",
        Some(("1", factor)) => factor,
        _ => text,
    };
    let (sign, digits) = text.split_at(usize::from(text.starts_with('-')));
    if digits.len() > 4 && digits.bytes().all(|c| c.is_ascii_digit()) {
        return Ok(format!("{sign}{}", grouped(digits)));
    }
    Ok(text.replace("::", "_"))
}

/// A number with a separator before each three digits.
fn grouped(digits: &str) -> String {
    let mut text = String::new();
    for (i, digit) in digits.char_indices() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('_');
        }
        text.push(digit);
    }
    text
}

/// The text of a C++ string literal without escapes, as a byte string literal.
fn text_literal(text: &str) -> Result<String, String> {
    let inner = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.contains(['"', '\\']))
        .ok_or_else(|| format!("the string `{text}`"))?;
    Ok(format!("b\"{}\"", inner.as_bytes().escape_ascii()))
}

/// The file's variable type, `SLE_FILE_I16 | SLE_VAR_U16` or one name.
fn var_type(text: &str) -> Result<String, String> {
    let mut names = Vec::new();
    for name in text.split('|').map(str::trim) {
        identifier(name)?;
        names.push(format!("VarTypes::{name}"));
    }
    let first = names.remove(0);
    Ok(names
        .iter()
        .fold(first, |all, name| format!("{all}.or({name})")))
}

/// The word lists of a preamble: `static constexpr std::initializer_list<std::string_view>` and
/// `_old_diff_settings`.
fn word_lists(preamble: &Group, lists: &mut Vec<(String, String)>) -> Result<(), String> {
    for (line, _) in &preamble.items {
        let declaration = [
            "static constexpr std::initializer_list<std::string_view> ",
            "const std::array<std::string, GAME_DIFFICULTY_NUM> ",
        ]
        .iter()
        .find_map(|start| line.strip_prefix(start));
        let Some((name, rest)) = declaration.and_then(|rest| rest.split_once('{')) else {
            continue;
        };
        identifier(name)?;
        let words = rest
            .strip_suffix("};")
            .ok_or_else(|| format!("the word list `{name}`"))?;
        let mut list = String::new();
        for word in words.split(',').map(str::trim) {
            let word = text_literal(word.strip_suffix("sv").unwrap_or(word))?;
            write!(list, "{word}, ").expect("writing to a String is infallible");
        }
        let constant = name.trim_start_matches('_').to_uppercase();
        let text = format!("/// `{name}`.\npub(crate) static {constant}: &[&[u8]] = &[{list}];\n");
        lists.push((constant, text));
    }
    Ok(())
}

/// The `SettingDesc` of one row.
fn descriptor(row: &Row<'_>, base: &str, validated: bool) -> Result<String, String> {
    let keys = &row.row.items;
    if let Some((key, _)) = (keys.iter()).find(|(key, _)| !KEYS.contains(&format!(" {key} "))) {
        return Err(format!("the key `{key}`"));
    }
    let kind = row.row.name.as_str();
    let (_, what) = kind
        .split_once('_')
        .ok_or_else(|| format!("the kind `{kind}`"))?;
    let conv = if what == "BOOL" {
        "VarTypes::SLE_BOOL".to_owned()
    } else {
        var_type(row.get("type")?)?
    };
    let save = save(row, what, base, &conv)?;
    let (flags, startup) = (row.flags()?, row.get("startup")?);
    if startup != "true" && startup != "false" {
        return Err(format!("the startup value `{startup}`"));
    }
    let (limits, body) = match what {
        "LIST" => {
            let def = text_literal(row.get("def")?)?;
            ("Limits::NONE".to_owned(), format!("Body::List({def})"))
        }
        "SSTR" => ("Limits::NONE".to_owned(), string_body(row)?),
        _ => {
            // Only the templates of these two kinds have words.
            let words = if what == "OMANY" || what == "MMANY" {
                row.words()?
            } else {
                String::new()
            };
            let limits = limits(row, what, &words, validated.then_some(&conv))?;
            (limits, int_body(row, what, &words)?)
        }
    };
    Ok(format!(
        "SettingDesc::new({flags}, {startup}, {save}, {limits}, {body})"
    ))
}

/// The `SaveLoad` of a row, whose variable has the type `conv`.
fn save(row: &Row<'_>, what: &str, base: &str, conv: &str) -> Result<String, String> {
    let kind = row.row.name.as_str();
    let name = if kind.starts_with("SDTG_") {
        text_literal(row.get("name")?)?
    } else {
        format!("b\"{}\"", row.get("var")?)
    };
    let place = row.place(kind, base)?;
    let (cmd, length) = match what {
        "VAR" | "BOOL" | "OMANY" | "MMANY" => ("SL_VAR", "1".to_owned()),
        "SSTR" => ("SL_RUSTSTR", "place.size".to_owned()),
        // `lengthof` of the member, where the row gives no length.
        "LIST" if kind == "SDTG_LIST" => {
            let length = row.get("length")?;
            let number = length.parse::<u16>();
            number.map_err(|error| format!("the length `{length}`: {error}"))?;
            ("SL_ARR", length.to_owned())
        }
        "LIST" => ("SL_ARR", format!("place.size / var_size({conv})")),
        _ => return Err(format!("the kind `{kind}`")),
    };
    let version = |key| {
        let version = row.get(key)?;
        identifier(version)?;
        Ok::<_, String>(format!("SaveLoadVersion::{version}"))
    };
    Ok(format!(
        "{{ let place = {place}; save({name}, SaveLoadType::{cmd}, place, {conv}, {length}, {}, {}) }}",
        version("from")?,
        version("to")?
    ))
}

/// The body of a string.
fn string_body(row: &Row<'_>) -> Result<String, String> {
    // Only the template of `SDTC_SSTR` passes a length.
    let max_length = if row.row.name == "SDTC_SSTR" {
        expression(row.get("length")?)?
    } else {
        "0".to_owned()
    };
    Ok(format!(
        "Body::String(StringSettingDesc {{ def: {}, max_length: uint({max_length}), pre_check: {}, post_callback: {} }})",
        text_literal(row.get("def")?)?,
        row.callback("pre_cb")?,
        row.callback("post_cb")?
    ))
}

/// The category and the bounds of a number; the maximum must fit the type `validated`.
fn limits(
    row: &Row<'_>,
    what: &str,
    words: &str,
    validated: Option<&String>,
) -> Result<String, String> {
    let zero = || "0".to_owned();
    let (min, max, interval) = match what {
        "BOOL" => (zero(), "1".to_owned(), zero()),
        "OMANY" => (zero(), expression(row.get("max")?)?, zero()),
        "MMANY" => (zero(), format!("(1 << {words}.len()) - 1"), zero()),
        _ => (
            expression(row.get("min")?)?,
            expression(row.get("max")?)?,
            expression(row.get("interval")?)?,
        ),
    };
    let max = match validated {
        Some(conv) => format!("valid_max({max}, {conv})"),
        None => max,
    };
    let cat = row.get("cat")?;
    identifier(cat)?;
    Ok(format!(
        "Limits {{ cat: SettingCategory::{cat}, min: int({min}), max: uint({max}), interval: int({interval}) }}"
    ))
}

/// The body of a number.
fn int_body(row: &Row<'_>, what: &str, words: &str) -> Result<String, String> {
    let def = match (what, row.get("def")?) {
        ("BOOL", "true") => "1".to_owned(),
        ("BOOL", "false") => "0".to_owned(),
        ("BOOL", def) => return Err(format!("the default `{def}`")),
        (_, def) => expression(def)?,
    };
    let range = if what == "VAR" {
        row.callback("range_cb")?
    } else {
        "None".to_owned()
    };
    let int = format!(
        "IntSettingDesc {{ def: int({def}), str: {}, str_help: {}, str_val: {}, pre_check: {}, post_callback: {}, get_title_cb: {}, get_help_cb: {}, get_value_params_cb: {}, get_def_cb: {}, get_range_cb: {range} }}",
        row.string_id("str")?,
        row.string_id("strhelp")?,
        row.string_id("strval")?,
        row.callback("pre_cb")?,
        row.callback("post_cb")?,
        row.callback("str_cb")?,
        row.callback("help_cb")?,
        row.callback("val_cb")?,
        row.callback("def_cb")?
    );
    Ok(match what {
        "BOOL" => format!("Body::Bool({int})"),
        // Only the template of `SDT_OMANY` passes `load`.
        "OMANY" => {
            let convert = if row.row.name == "SDT_OMANY" {
                row.callback("load")?
            } else {
                "None".to_owned()
            };
            format!("Body::OneOfMany({int}, {words}, {convert})")
        }
        "MMANY" => format!("Body::ManyOfMany({int}, {words})"),
        _ => format!("Body::Int({int})"),
    })
}

/// The table of one file, whose word lists go to `lists` with their names.
fn table(
    stem: &str,
    text: &str,
    dedicated: bool,
    lists: &mut Vec<(String, String)>,
) -> Result<String, String> {
    let mut ini = Ini::default();
    let mut reader = IniReader::default();
    for line in text.split_inclusive('\n') {
        reader.read_line(line.as_bytes(), &mut ini);
    }
    if !ini.errors.is_empty() {
        return Err(ini.errors.join("; "));
    }
    let group = |name: &str| {
        ini.groups
            .iter()
            .find(|group| group.name == name)
            .ok_or_else(|| format!("no group `{name}`"))
    };
    let (preamble, templates) = (group("pre-amble")?, group("templates")?);
    let (validation, defaults) = (group("validation")?, group("defaults")?);

    let mut out = String::new();
    word_lists(preamble, lists)?;
    // The table of a file is behind the one condition its preamble may open.
    match preamble
        .items
        .iter()
        .find(|(line, _)| line.starts_with("#if "))
    {
        None => {}
        Some((line, _)) if line == "#if defined(_WIN32) && !defined(DEDICATED)" => {
            if dedicated {
                return Ok(out);
            }
            out.push_str("#[cfg(windows)]\n");
        }
        Some((line, _)) => return Err(format!("the condition `{line}`")),
    }
    let name = stem.to_uppercase();
    writeln!(
        out,
        "/// `_{stem}`.\npub(crate) static {name}: &[SettingDesc] = &["
    )
    .expect("writing to a String is infallible");
    let special = [
        "pre-amble",
        "post-amble",
        "templates",
        "validation",
        "defaults",
    ];
    for row in &ini.groups {
        if special.contains(&row.name.as_str()) {
            continue;
        }
        let place = || {
            let var = row.get("var").unwrap_or("?");
            format!("[{}] {var}", row.name)
        };
        let base = templates
            .get(&row.name)
            .and_then(|template| template.split_once('('))
            .and_then(|(_, arguments)| arguments.split_once(','))
            .map(|(base, _)| base.trim())
            .ok_or_else(|| format!("{}: no template", place()))?;
        let validated = validation.get(&row.name).is_some();
        let row = Row { row, defaults };
        let error = |error| format!("{}: not translated: {error}", place());
        if let Some(condition) = row.condition(dedicated).map_err(error)? {
            let descriptor = descriptor(&row, base, validated).map_err(error)?;
            writeln!(out, "{condition}{descriptor},").expect("writing to a String is infallible");
        }
    }
    out.push_str("];\n");
    Ok(out)
}

/// The tables of the `.ini` files in `folder`, in the order of their names.
pub(crate) fn tables(folder: &Path, dedicated: bool) -> Result<String, String> {
    let read = |error: std::io::Error| format!("{}: {error}", folder.display());
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(read)? {
        let path = entry.map_err(read)?.path();
        if path.extension().is_some_and(|extension| extension == "ini") {
            files.push(path);
        }
    }
    files.sort();
    let (mut out, mut lists) = (String::new(), Vec::new());
    for path in files {
        let text = std::fs::read_to_string(&path).map_err(read)?;
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| format!("{}: its name", path.display()))?;
        let table = table(stem, &text, dedicated, &mut lists)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        out.push_str(&table);
        if stem == "misc_settings" {
            // The tests run without the font rows of a build that has no true type font, so they
            // compare a copy of the table that has them.
            let copy = (table.replace("#[cfg(any(feature = \"freetype\", windows))]\n", ""))
                .replace("MISC_SETTINGS: ", "MISC_SETTINGS_WITH_FONTS: ")
                .replace(
                    "/// `_misc_settings`.",
                    "/// `_misc_settings` with every font row.\n#[cfg(all(test, target_os = \"linux\"))]",
                );
            out.push_str(&copy);
        }
    }
    // `_place_houses` is in no row; `HandleOldDiffCustom` reads `_old_diff_settings`.
    lists.retain(|(name, _)| name == "OLD_DIFF_SETTINGS" || out.contains(&format!(", {name}")));
    out.extend(lists.into_iter().map(|(_, text)| text));
    Ok(out)
}
