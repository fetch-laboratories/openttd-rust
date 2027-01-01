/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Hotkey related functions (`hotkeys.h` and `.cpp`): the hotkeys of each kind of window, their
//! file, and the hotkeys that work without their window.
//!
//! The lists stand in the order in which the original's register at its start, which is the order
//! in which its files are linked. The player sees it: `hotkeys.cfg` is written in it, and the
//! first list that takes a global key gets it.
//!
//! A Rust list is a [`HotkeyList`] in a `static`, which the description of its window names
//! (`RustWindowDesc::with_hotkeys`). It needs no registration: loading the file takes the lists from
//! the installed descriptions (`RustWindows`), and one that several share counts once. A C++ list
//! hands its items over in its constructor.
//!
//! Safety contract: the constructors run before `main`, one after the other. Later only the main
//! thread uses the lists. No borrow of them spans a call of a handler.

use crate::byte_strings::native_str_equals_ignore_case;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_type::WindowKeyCodes;
use crate::ini::save_to_disk;
use crate::ini_type::IniLoadFile;
use crate::services::{ByteSpan, ffi_slice};
use crate::services_assert::native_assert;
use crate::window::installed::rust_windows;
use crate::window_type::EventState;
use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view};
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};
use std::collections::BTreeSet;

/// `GlobalHotkeyHandlerFunc`: handles a hotkey of a window that need not be open.
type GlobalHotkeyHandlerFunc = extern "C" fn(i32) -> EventState;

/// `Hotkey` of a Rust list: what the game sets, before the player's file changes the keycodes.
#[derive(Debug)]
pub struct Hotkey {
    default_keycodes: &'static [u16],
    name: &'static str,
    num: i32,
}

impl Hotkey {
    /// Create a new hotkey with its default keycodes, of which there may be none. `name` is its
    /// name in the file, and `num` its number, which should be unique within the hotkey list: a
    /// widget ID, where `Window::OnHotkey` shall click the widget or enter the edit box.
    #[must_use]
    pub const fn new(default_keycodes: &'static [u16], name: &'static str, num: i32) -> Self {
        Self {
            default_keycodes,
            name,
            num,
        }
    }
}

/// `HotkeyList`: list of hotkeys for a window.
#[derive(Debug)]
pub struct HotkeyList {
    /// What the description of the window points at.
    record: HotkeyListRecord,
    items: &'static [Hotkey],
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    global_hotkey_handler: Option<GlobalHotkeyHandlerFunc>,
}

impl HotkeyList {
    /// A list, for a `static`. `ini_group` is the name of its group in the file. With another name
    /// than the original's lists have it does not compile.
    ///
    /// # Panics
    /// `ini_group` is no name of the original's.
    #[must_use]
    pub const fn new(
        ini_group: &str,
        items: &'static [Hotkey],
        global_hotkey_handler: Option<GlobalHotkeyHandlerFunc>,
    ) -> Self {
        let place = place_of(ini_group.as_bytes()).expect("a name among HOTKEY_LIST_NAMES");
        #[cfg(not(all(
            not(openttd_dedicated),
            any(windows, feature = "sdl2", feature = "allegro")
        )))]
        let _ = global_hotkey_handler;
        Self {
            record: HotkeyListRecord { place },
            items,
            #[cfg(all(
                not(openttd_dedicated),
                any(windows, feature = "sdl2", feature = "allegro")
            ))]
            global_hotkey_handler,
        }
    }

    /// `HotkeyList::CheckMatch(keycode)`: the number of the matching hotkey, or -1.
    #[must_use]
    pub fn check_match(&'static self, keycode: u16) -> i32 {
        self.record.check_match(keycode)
    }

    /// What the description of the window points at.
    pub(crate) const fn record(&'static self) -> &'static HotkeyListRecord {
        &self.record
    }
}

/// A hotkey with the keycodes that the player has for it.
struct BoundHotkey {
    /// The name in the file.
    name: Vec<u8>,
    /// Number of this hotkey, should be unique within the hotkey list.
    num: i32,
    /// The keycodes that match it.
    keycodes: BTreeSet<u16>,
}

impl From<&Hotkey> for BoundHotkey {
    fn from(hotkey: &Hotkey) -> Self {
        Self {
            name: hotkey.name.into(),
            num: hotkey.num,
            keycodes: hotkey.default_keycodes.iter().copied().collect(),
        }
    }
}

/// The hotkeys of a list of either language.
struct BoundHotkeys {
    /// The hotkeys. A list that nobody registered has none, and is not in the original's list.
    items: Vec<BoundHotkey>,
    /// What handles its global hotkeys.
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    global_hotkey_handler: Option<GlobalHotkeyHandlerFunc>,
}

impl BoundHotkeys {
    /// A list before it is registered.
    const NONE: Self = Self {
        items: Vec::new(),
        #[cfg(all(
            not(openttd_dedicated),
            any(windows, feature = "sdl2", feature = "allegro")
        ))]
        global_hotkey_handler: None,
    };

    /// `HotkeyList::Load` of the list with the name `ini_group`.
    fn load(&mut self, ini_group: &str, ini: &IniLoadFile) {
        let Some(group) = ini.group(ini_group.as_bytes()) else {
            return;
        };
        for hotkey in &mut self.items {
            if let Some(item) = group.item(&hotkey.name) {
                hotkey.keycodes.clear();
                if let Some(value) = item.value() {
                    parse_hotkeys(hotkey, value);
                }
            }
        }
    }

    /// `HotkeyList::Save` of the list with the name `ini_group`.
    fn save(&self, ini_group: &str, ini: &mut IniLoadFile) {
        let group = ini.get_or_create_group(ini_group.as_bytes());
        for hotkey in &self.items {
            let item = group.get_or_create_item(&hotkey.name);
            item.set_value(&save_keycodes(hotkey));
        }
    }

    /// `HotkeyList::CheckMatch`: the number of the first hotkey that a keycode matches, or -1.
    /// `global_only` limits the check to global hotkeys, which match in any case.
    fn check_match(&self, keycode: u16, global_only: bool) -> i32 {
        let global = keycode | WindowKeyCodes::WKC_GLOBAL_HOTKEY.to_underlying();
        self.items
            .iter()
            .find(|hotkey| {
                hotkey.keycodes.contains(&global)
                    || (!global_only && hotkey.keycodes.contains(&keycode))
            })
            .map_or(-1, |hotkey| hotkey.num)
    }
}

/// The names of all `HotkeyList`s, in the original's order.
const HOTKEY_LIST_NAMES: [&str; 24] = [
    "aidebug",
    "airtoolbar",
    "buildvehicle",
    "dockstoolbar",
    "industrydirectory",
    "global",
    "buildobject",
    "order",
    "railtoolbar",
    "buildrailstation",
    "buildrailwaypoint",
    "roadtoolbar",
    "tramtoolbar",
    "buildroadstop",
    "buildtramstop",
    "buildroadwaypoint",
    "signlist",
    "terraform",
    "terraform_editor",
    "maintoolbar",
    "scenedit_maintoolbar",
    "towndirectory",
    "buildhouse",
    "vehicleview",
];

/// The place of a list among [`HOTKEY_LIST_NAMES`].
const fn place_of(ini_group: &[u8]) -> Option<usize> {
    let mut place = 0;
    while place < HOTKEY_LIST_NAMES.len() {
        let name = HOTKEY_LIST_NAMES[place].as_bytes();
        let mut same = 0;
        while same < name.len() && same < ini_group.len() && name[same] == ini_group[same] {
            same += 1;
        }
        if same == name.len() && same == ini_group.len() {
            return Some(place);
        }
        place += 1;
    }
    None
}

/// `_hotkey_lists`: list of all `HotkeyList`s, in the places of their names.
static HOTKEY_LISTS: GameState<[BoundHotkeys; 24]> = GameState::new([BoundHotkeys::NONE; 24]);

/// `_hotkeys_file`: config file to store the hotkeys.
static HOTKEYS_FILE: GameState<Vec<u8>> = GameState::new(Vec::new());

/// The lists, for a call that enters no window.
#[expect(unsafe_code, reason = "borrows the module's static")]
fn with_lists<R>(action: impl FnOnce(&mut [BoundHotkeys; 24]) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with the closure, which calls no handler.
    action(unsafe { &mut *HOTKEY_LISTS.get() })
}

crate::abi::shared_records! {
    fn abi_record;
    /// What a `HotkeyList` of either language is to the description of its window.
    #[derive(Debug)]
    "OpenTTDHotkeyList" ["hotkeys"] => pub struct HotkeyListRecord {
        /// The place of the list among all.
        pub place: usize,
    }
}

impl HotkeyListRecord {
    /// The name of the group in the file.
    #[must_use]
    pub const fn ini_group(&self) -> &'static str {
        HOTKEY_LIST_NAMES[self.place]
    }

    /// `HotkeyList::CheckMatch(keycode)`: the number of the matching hotkey, or -1.
    pub(crate) fn check_match(&self, keycode: u16) -> i32 {
        with_lists(|lists| lists[self.place].check_match(keycode, false))
    }
}

/// `_keycode_to_name`: non-standard keycodes that can be used in the hotkeys config file.
const KEYCODE_TO_NAME: [(&str, WindowKeyCodes); 54] = {
    use WindowKeyCodes as Key;
    [
        ("SHIFT", Key::WKC_SHIFT),
        ("CTRL", Key::WKC_CTRL),
        ("ALT", Key::WKC_ALT),
        ("META", Key::WKC_META),
        ("GLOBAL", Key::WKC_GLOBAL_HOTKEY),
        ("ESC", Key::WKC_ESC),
        ("BACKSPACE", Key::WKC_BACKSPACE),
        ("INS", Key::WKC_INSERT),
        ("DEL", Key::WKC_DELETE),
        ("PAGEUP", Key::WKC_PAGEUP),
        ("PAGEDOWN", Key::WKC_PAGEDOWN),
        ("END", Key::WKC_END),
        ("HOME", Key::WKC_HOME),
        ("RETURN", Key::WKC_RETURN),
        ("SPACE", Key::WKC_SPACE),
        ("F1", Key::WKC_F1),
        ("F2", Key::WKC_F2),
        ("F3", Key::WKC_F3),
        ("F4", Key::WKC_F4),
        ("F5", Key::WKC_F5),
        ("F6", Key::WKC_F6),
        ("F7", Key::WKC_F7),
        ("F8", Key::WKC_F8),
        ("F9", Key::WKC_F9),
        ("F10", Key::WKC_F10),
        ("F11", Key::WKC_F11),
        ("F12", Key::WKC_F12),
        ("BACKQUOTE", Key::WKC_BACKQUOTE),
        ("PAUSE", Key::WKC_PAUSE),
        ("NUM_DIV", Key::WKC_NUM_DIV),
        ("NUM_MUL", Key::WKC_NUM_MUL),
        ("NUM_MINUS", Key::WKC_NUM_MINUS),
        ("NUM_PLUS", Key::WKC_NUM_PLUS),
        ("NUM_ENTER", Key::WKC_NUM_ENTER),
        ("NUM_DOT", Key::WKC_NUM_DECIMAL),
        ("SLASH", Key::WKC_SLASH),
        ("/", Key::WKC_SLASH), // deprecated, use SLASH
        ("SEMICOLON", Key::WKC_SEMICOLON),
        (";", Key::WKC_SEMICOLON), // deprecated, use SEMICOLON
        ("EQUALS", Key::WKC_EQUALS),
        ("=", Key::WKC_EQUALS), // deprecated, use EQUALS
        ("L_BRACKET", Key::WKC_L_BRACKET),
        ("[", Key::WKC_L_BRACKET), // deprecated, use L_BRACKET
        ("BACKSLASH", Key::WKC_BACKSLASH),
        ("\\", Key::WKC_BACKSLASH), // deprecated, use BACKSLASH
        ("R_BRACKET", Key::WKC_R_BRACKET),
        ("]", Key::WKC_R_BRACKET), // deprecated, use R_BRACKET
        ("SINGLEQUOTE", Key::WKC_SINGLEQUOTE),
        ("'", Key::WKC_SINGLEQUOTE), // deprecated, use SINGLEQUOTE
        ("COMMA", Key::WKC_COMMA),
        ("PERIOD", Key::WKC_PERIOD),
        (".", Key::WKC_PERIOD), // deprecated, use PERIOD
        ("MINUS", Key::WKC_MINUS),
        ("-", Key::WKC_MINUS), // deprecated, use MINUS
    ]
};

/// `WKC_SPECIAL_KEYS`.
const SPECIAL_KEYS: u16 = WindowKeyCodes::WKC_SPECIAL_KEYS.to_underlying();

/// `ParseCode`: try to parse a single part of a keycode. Returns the code of a key, or nothing if
/// the part is no key.
fn parse_code(keystr: &[u8]) -> Option<u16> {
    let keystr = trim_view(keystr, WHITESPACE_NO_NEWLINE);
    for (name, keycode) in KEYCODE_TO_NAME {
        if native_str_equals_ignore_case(keystr, name.as_bytes()) {
            return Some(keycode.to_underlying());
        }
    }
    match *keystr {
        // Ignore invalid keycodes
        [c] if c < 128 => Some(c.to_ascii_uppercase().into()),
        _ => None,
    }
}

/// `ParseKeycode`: parse a string representation of a keycode. Returns nothing for an invalid one.
fn parse_keycode(keystr: &[u8]) -> Option<u16> {
    if keystr.is_empty() {
        return None;
    }
    let mut consumer = StringConsumer::new(keystr);
    let mut keycode = 0;
    while consumer.any_bytes_left() {
        let cur = consumer.read_until_char(b'+', SeparatorUsage::SKIP_ONE_SEPARATOR);
        let code = parse_code(cur)?;
        if code & SPECIAL_KEYS != 0 {
            // Some completely wrong keycode we don't support.
            if code & !SPECIAL_KEYS != 0 {
                return None;
            }
        } else if keycode & !SPECIAL_KEYS != 0 {
            // Ignore the code if it has more then 1 letter.
            return None;
        }
        keycode |= code;
    }
    Some(keycode)
}

/// `ParseHotkeys`: parse a string to the keycodes it represents, and add them to a hotkey.
fn parse_hotkeys(hotkey: &mut BoundHotkey, value: &[u8]) {
    let mut consumer = StringConsumer::new(value);
    while consumer.any_bytes_left() {
        let keystr = consumer.read_until_char(b',', SeparatorUsage::SKIP_ONE_SEPARATOR);
        hotkey.keycodes.extend(parse_keycode(keystr));
    }
}

/// `KeycodeToString`: append the string representation of a keycode.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original appends the uint16_t as a char"
)]
fn append_keycode(str: &mut Vec<u8>, keycode: u16) {
    for (name, modifier) in [
        ("GLOBAL+", WindowKeyCodes::WKC_GLOBAL_HOTKEY),
        ("SHIFT+", WindowKeyCodes::WKC_SHIFT),
        ("CTRL+", WindowKeyCodes::WKC_CTRL),
        ("ALT+", WindowKeyCodes::WKC_ALT),
        ("META+", WindowKeyCodes::WKC_META),
    ] {
        if keycode & modifier.to_underlying() != 0 {
            str.extend(name.as_bytes());
        }
    }
    let keycode = keycode & !SPECIAL_KEYS;

    for (name, named) in KEYCODE_TO_NAME {
        if named.to_underlying() == keycode {
            str.extend(name.as_bytes());
            return;
        }
    }
    native_assert!(keycode < 128);
    str.push(keycode as u8);
}

/// `SaveKeycodes`: convert all keycodes attached to a hotkey to a single string. If multiple
/// keycodes are attached to the hotkey, they are split by a comma.
fn save_keycodes(hotkey: &BoundHotkey) -> Vec<u8> {
    let mut str = Vec::new();
    for &keycode in &hotkey.keycodes {
        if !str.is_empty() {
            str.push(b',');
        }
        append_keycode(&mut str, keycode);
    }
    str
}

/// `_hotkeys_file`.
#[expect(unsafe_code, reason = "copies the module's static")]
fn hotkeys_file() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*HOTKEYS_FILE.get() }.clone()
}

/// Name `_hotkeys_file`.
#[expect(unsafe_code, reason = "stores to the module's static")]
pub(crate) fn set_hotkeys_file(name: Vec<u8>) {
    // SAFETY: The module's contract; the borrow ends with the store.
    unsafe { *HOTKEYS_FILE.get() = name };
}

/// Give the Rust lists of these descriptions their default keycodes, as the original's
/// constructors do before `main`. A list that has its hotkeys already keeps them: several
/// descriptions share it, or some of its windows are still C++ and so it has registered itself.
fn register_rust_lists(
    lists: &mut [BoundHotkeys; 24],
    used: impl Iterator<Item = &'static HotkeyList>,
) {
    for list in used {
        let bound = &mut lists[list.record.place];
        if bound.items.is_empty() {
            bound.items = list.items.iter().map(BoundHotkey::from).collect();
            #[cfg(all(
                not(openttd_dedicated),
                any(windows, feature = "sdl2", feature = "allegro")
            ))]
            {
                bound.global_hotkey_handler = list.global_hotkey_handler;
            }
        }
    }
}

/// `LoadHotkeysFromConfig`: load the hotkeys from the config file. The game does so once, before it
/// uses any.
pub(crate) fn load_hotkeys_from_config() {
    let ini = IniLoadFile::from_disk(&hotkeys_file(), Subdirectory::NO_DIRECTORY);
    let rust_lists = rust_windows()
        .descs
        .iter()
        .filter_map(|(_, _, desc)| desc.hotkeys());
    with_lists(|lists| {
        register_rust_lists(lists, rust_lists);
        for (list, name) in lists.iter_mut().zip(HOTKEY_LIST_NAMES) {
            list.load(name, &ini);
        }
    });
}

/// `SaveHotkeysToConfig`: save the hotkeys to the config file.
pub(crate) fn save_hotkeys_to_config() {
    let file = hotkeys_file();
    let mut ini = IniLoadFile::from_disk(&file, Subdirectory::NO_DIRECTORY);
    with_lists(|lists| {
        for (list, name) in lists.iter().zip(HOTKEY_LIST_NAMES) {
            if !list.items.is_empty() {
                list.save(name, &mut ini);
            }
        }
    });
    save_to_disk(&ini, &file);
}

/// `HandleGlobalHotkeys`: offer a key to the global hotkeys of each list, until one takes it.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
pub(crate) fn handle_global_hotkeys(keycode: u16) {
    for place in 0..with_lists(|lists| lists.len()) {
        let matched = with_lists(|lists| {
            let handler = lists[place].global_hotkey_handler?;
            Some((handler, lists[place].check_match(keycode, true)))
        });
        if let Some((handler, hotkey)) = matched
            && hotkey >= 0
            && handler(hotkey) == EventState::ES_HANDLED
        {
            return;
        }
    }
}

/// The constructor of a C++ `HotkeyList`. Returns the place of the list.
///
/// # Safety
/// `ini_group` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's string")]
pub unsafe extern "C" fn openttd_rust_hotkey_list_register(
    ini_group: ByteSpan,
    global_hotkey_handler: Option<GlobalHotkeyHandlerFunc>,
) -> usize {
    // SAFETY: This function's contract.
    let ini_group = unsafe { ini_group.bytes() };
    let place = place_of(ini_group).expect("a new list of hotkeys has a name of the original's");
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    with_lists(|lists| lists[place].global_hotkey_handler = global_hotkey_handler);
    #[cfg(not(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    )))]
    let _ = global_hotkey_handler;
    place
}

/// Add a hotkey to a list, with its default keycodes.
///
/// # Safety
/// `name` views live bytes, and there are `count` keycodes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's hotkey")]
pub unsafe extern "C" fn openttd_rust_hotkey_list_add(
    list: &HotkeyListRecord,
    name: ByteSpan,
    num: i32,
    keycodes: *const u16,
    count: usize,
) {
    // SAFETY: This function's contract.
    let (name, keycodes) = unsafe { (name.bytes(), ffi_slice(keycodes, count)) };
    let hotkey = BoundHotkey {
        name: name.to_vec(),
        num,
        keycodes: keycodes.iter().copied().collect(),
    };
    with_lists(|lists| lists[list.place].items.push(hotkey));
}

#[cfg(test)]
mod tests {
    use super::{BoundHotkeys, Hotkey, HotkeyList, place_of, register_rust_lists};

    static SHARED: HotkeyList = HotkeyList::new(
        "railtoolbar",
        &[
            Hotkey::new(&[b'1' as u16, b'2' as u16], "two", 7),
            Hotkey::new(&[], "none", 8),
        ],
        None,
    );
    static EARLIER: HotkeyList =
        HotkeyList::new("airtoolbar", &[Hotkey::new(&[b'A' as u16], "a", 9)], None);

    /// The lists stand in the original's order, whatever that of the descriptions is, and one that
    /// two descriptions share has each hotkey once.
    #[test]
    fn rust_lists_keep_the_originals_order_and_count_once() {
        let mut lists = [BoundHotkeys::NONE; 24];
        register_rust_lists(&mut lists, [&SHARED, &EARLIER, &SHARED].into_iter());

        let found: Vec<_> = lists
            .iter()
            .enumerate()
            .flat_map(|(place, list)| list.items.iter().map(move |hotkey| (place, hotkey.num)))
            .collect();
        assert_eq!(found, [(1, 9), (8, 7), (8, 8)]);
        assert_eq!(place_of(b"railtoolbar"), Some(8));
        assert_eq!(lists[8].check_match(b'2'.into(), false), 7);
        assert_eq!(lists[8].check_match(b'2'.into(), true), -1);
        assert_eq!(place_of(b"rail"), None);
    }
}
