/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file hotkeys.h %Hotkey related functions. */

#ifndef HOTKEYS_H
#define HOTKEYS_H

#include "gfx_type.h"
#include "window_type.h"
#include "string_type.h"
#include "rust/string_services.h"
#include "rust/call_ffi.h"

/** Handler of a hotkey of a window that need not be open. */
typedef EventState (*GlobalHotkeyHandlerFunc)(int hotkey);

#include "abi-record-hotkeys.h"
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_hotkey_list_add(const OpenTTDHotkeyList &list, OpenTTDByteSpan name, int32_t num, const uint16_t *keycodes, size_t count);
int32_t OPENTTD_RUST_CALL openttd_rust_hotkey_list_check_match(const OpenTTDHotkeyList &list, uint16_t keycode);
size_t OPENTTD_RUST_CALL openttd_rust_hotkey_list_register(OpenTTDByteSpan ini_group, GlobalHotkeyHandlerFunc global_hotkey_handler);
void OPENTTD_RUST_CALL openttd_rust_load_hotkeys_from_config();
void OPENTTD_RUST_CALL openttd_rust_save_hotkeys_to_config();
}

/**
 * All data for a single hotkey. The name (for saving/loading a configfile),
 * a list of keycodes and a number to help identifying this hotkey.
 */
struct Hotkey {
	/**
	 * Create a new Hotkey object with a single default keycode.
	 * @param default_keycode The default keycode for this hotkey, or 0 for none.
	 * @param name The name of this hotkey.
	 * @param num Number of this hotkey, should be unique within the hotkey list.
	 */
	Hotkey(uint16_t default_keycode, const std::string &name, int num) : name(name), num(num)
	{
		if (default_keycode != 0) this->keycodes.push_back(default_keycode);
	}

	/**
	 * Create a new Hotkey object with multiple default keycodes.
	 * @param default_keycodes The default keycodes.
	 * @param name The name of this hotkey.
	 * @param num Number of this hotkey, should be unique within the hotkey list.
	 */
	Hotkey(const std::vector<uint16_t> &default_keycodes, const std::string &name, int num) : name(name), num(num), keycodes(default_keycodes) {}

	std::string name;
	int num;
	std::vector<uint16_t> keycodes;
};

/**
 * List of hotkeys for a window. Rust (`hotkeys.rs`) holds the hotkeys, and has a place for each list by its name.
 */
struct HotkeyList : OpenTTDHotkeyList {
	HotkeyList(const std::string &ini_group, const std::vector<Hotkey> &items, GlobalHotkeyHandlerFunc global_hotkey_handler = nullptr) :
		OpenTTDHotkeyList{openttd_rust_hotkey_list_register(RustByteSpan(ini_group), global_hotkey_handler)}
	{
		for (const Hotkey &hotkey : items) {
			openttd_rust_hotkey_list_add(*this, RustByteSpan(hotkey.name), hotkey.num, hotkey.keycodes.data(), hotkey.keycodes.size());
		}
	}

	HotkeyList(const HotkeyList &) = delete;

	/**
	 * Check if a keycode is bound to something.
	 * @param keycode The keycode that was pressed.
	 * @return The number of the matching hotkey or -1.
	 */
	int CheckMatch(uint16_t keycode) const { return openttd_rust_hotkey_list_check_match(*this, keycode); }
};

bool IsQuitKey(uint16_t keycode);

/** Load the hotkeys from the config file. */
inline void LoadHotkeysFromConfig() { openttd_rust_load_hotkeys_from_config(); }
/** Save the hotkeys to the config file. */
inline void SaveHotkeysToConfig() { openttd_rust_save_hotkeys_to_config(); }

#endif /* HOTKEYS_H */
