/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file settings.cpp
 * All actions handling saving and loading of the settings/configuration goes on in this file.
 * Rust owns the settings, their descriptors and what reads those (settings.rs); this file opens and
 * saves the configuration files, with their parts that are no setting of a table.
 * @see SettingDesc
 */

#include "stdafx.h"
#include <charconv>
#include "core/string_consumer.hpp"
#include "settings_internal.h"
#include "debug.h"
#include "currency.h"
#include "network/network.h"
#include "network/network_func.h"
#include "network/core/config.h"
#include "command_func.h"
#include "console_func.h"
#include "genworld.h"
#include "string_func.h"
#include "strings_func.h"
#include "window_func.h"
#include "company_func.h"
#include "rev.h"
#include "error.h"
#include "gamelog.h"
#include "settings_func.h"
#include "ini_type.h"
#include "ai/ai_config.hpp"
#include "game/game_config.hpp"
#include "newgrf_config.h"
#include "picker_func.h"
#include "newgrf_badge_config.h"
#include "base_media_base.h"
#include "base_media_graphics.h"
#include "fios.h"
#include "fileio_func.h"
#include "settings_cmd.h"

#include "table/strings.h"

#include "linkgraph/linkgraphschedule.h"
#include "vehicle_base.h"
#include "rust/owned_bytes.h"
#include "rust/settings_table_ffi.h"
#include "rust/session_ffi.h"
#include "rust/network_lifecycle_ffi.h"
#include "rail_gui.h"
#include "smallmap_gui.h"
#include "town.h"
#include "viewport_func.h"
#include "widget_type.h"
#include "order_func.h"
#include "train.h"
#include "timer/timer_game_calendar.h"
#include "rust/clock_ffi.h"
#include "rust/company_adapter.h"
#include "rust/vehicle_transaction_ffi.h"
#include "rust/engine_loading_ffi.h"
#include "rust/command_cost_services.h"
#include "rust/company_services.h"
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDSettingServices.hpp"

#include "safeguards.h"

std::string _config_file; ///< Configuration file of OpenTTD.
std::string _private_file; ///< Private configuration file of OpenTTD.
std::string _secrets_file; ///< Secrets configuration file of OpenTTD.
std::string _favs_file; ///< Picker favourites configuration file of OpenTTD.

/**
 * IniFile to store a configuration.
 */
class ConfigIniFile : public IniFile {
private:
	static inline const IniGroupNameList list_group_names = {
		"bans",
		"newgrf",
		"servers",
		"server_bind_addresses",
		"server_authorized_keys",
		"rcon_authorized_keys",
		"admin_authorized_keys"
	};

public:
	ConfigIniFile(const std::string &filename) : IniFile(list_group_names)
	{
		this->LoadFromDisk(filename, NO_DIRECTORY);
	}
};

/**
 * Ini-file versions.
 *
 * Sometimes we move settings between different ini-files, as we need to know
 * when we have to load/remove it from the old versus reading it from the new
 * location. These versions assist with situations like that.
 */
enum IniFileVersion : uint32_t {
	IFV_0,                                                 ///< 0  All versions prior to introduction.
	IFV_PRIVATE_SECRETS,                                   ///< 1  PR#9298  Moving of settings from openttd.cfg to private.cfg / secrets.cfg.
	IFV_GAME_TYPE,                                         ///< 2  PR#9515  Convert server_advertise to server_game_type.
	IFV_LINKGRAPH_SECONDS,                                 ///< 3  PR#10610 Store linkgraph update intervals in seconds instead of days.
	IFV_NETWORK_PRIVATE_SETTINGS,                          ///< 4  PR#10762 Move use_relay_service to private settings.

	IFV_AUTOSAVE_RENAME,                                   ///< 5  PR#11143 Renamed values of autosave to be in minutes.
	IFV_RIGHT_CLICK_CLOSE,                                 ///< 6  PR#10204 Add alternative right click to close windows setting.
	IFV_REMOVE_GENERATION_SEED,                            ///< 7  PR#11927 Remove "generation_seed" from configuration.

	IFV_MAX_VERSION,       ///< Highest possible ini-file version.
};

const uint16_t INIFILE_VERSION = (IniFileVersion)(IFV_MAX_VERSION - 1); ///< Current ini-file version of OpenTTD.

/**
 * Parse a string into a vector of uint32s.
 * @param str the string to be parsed. Each element in the list is separated by a comma or a space character
 * @return std::optional with a vector of parsed integers. The optional is empty upon an error.
 */
static std::optional<std::vector<uint32_t>> ParseIntList(std::string_view str)
{
	bool comma = false; // do we accept comma?
	std::vector<uint32_t> result;

	StringConsumer consumer{str};
	for (;;) {
		consumer.SkipUntilCharNotIn(StringConsumer::WHITESPACE_NO_NEWLINE);
		if (!consumer.AnyBytesLeft()) break;
		if (comma && consumer.ReadIf(",")) {
			/* commas are optional, but we only accept one between values */
			comma = false;
			continue;
		}
		auto v = consumer.TryReadIntegerBase<uint32_t>(10);
		if (!v.has_value()) return std::nullopt;
		result.push_back(*v);
		comma = true;
	}

	/* If we have read comma but no number after it, fail.
	 * We have read comma when (n != 0) and comma is not allowed */
	if (!result.empty() && !comma) return std::nullopt;

	return result;
}

/**
 * Loads all items from a 'grpname' section into a list
 * The list parameter can be a nullptr pointer, in this case nothing will be
 * saved and a callback function should be defined that will take over the
 * list-handling and store the data itself somewhere.
 * @param ini IniFile handle to the ini file with the source data
 * @param grpname character string identifying the section-header of the ini file that will be parsed
 * @param list new list with entries of the given section
 */
static void IniLoadSettingList(IniFile &ini, std::string_view grpname, StringList &list)
{
	const IniGroup *group = ini.GetGroup(grpname);

	if (group == nullptr) return;

	list.clear();

	for (const IniItem &item : group->Items()) {
		if (!item.Name().empty()) list.emplace_back(item.Name());
	}
}

/** \copydoc IniLoadSettingList(IniFile &, std::string_view, StringList &) */
static void IniLoadSettingList(IniFile &ini, std::string_view grpname, NetworkAuthorizedKeys &list)
{
	const IniGroup *group = ini.GetGroup(grpname);

	if (group == nullptr) return;

	std::vector<std::string_view> names;
	for (const IniItem &item : group->Items()) {
		if (!item.Name().empty()) names.push_back(item.Name());
	}
	list.Assign(names);
}

/**
 * Saves all items from a list into the 'grpname' section
 * The list parameter can be a nullptr pointer, in this case a callback function
 * should be defined that will provide the source data to be saved.
 * @param ini IniFile handle to the ini file where the destination data is saved
 * @param grpname character string identifying the section-header of the ini file
 * @param list pointer to an string(pointer) array that will be used as the
 *             source to be saved into the relevant ini section
 */
static void IniSaveSettingList(IniFile &ini, std::string_view grpname, const StringList &list)
{
	IniGroup &group = ini.GetOrCreateGroup(grpname);
	group.Clear();

	for (const auto &iter : list) {
		group.GetOrCreateItem(iter).SetValue("");
	}
}

/** \copydoc IniSaveSettingList(IniFile &, std::string_view, const StringList &) */
static void IniSaveSettingList(IniFile &ini, std::string_view grpname, const NetworkAuthorizedKeys &list)
{
	IniGroup &group = ini.GetOrCreateGroup(grpname);
	group.Clear();

	for (const auto &iter : list) {
		group.GetOrCreateItem(RustBytesView(iter)).SetValue("");
	}
}

/** Checks if any settings are set to incorrect values, and sets them to correct values in that case. */
static void ValidateSettings()
{
	/* Do not allow a custom sea level with the original land generator. */
	if (_settings_newgame.game_creation.land_generator == LG_ORIGINAL &&
			_settings_newgame.difficulty.quantity_sea_lakes == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY) {
		_settings_newgame.difficulty.quantity_sea_lakes = CUSTOM_SEA_LEVEL_MIN_PERCENTAGE;
	}
}

static void AILoadConfig(const IniFile &ini, std::string_view grpname)
{
	const IniGroup *group = ini.GetGroup(grpname);

	/* Clean any configured AI */
	for (CompanyID c = CompanyID::Begin(); c < MAX_COMPANIES; ++c) {
		AIConfig::GetConfig(c, AIConfig::SSS_FORCE_NEWGAME)->Change(std::nullopt);
	}

	/* If no group exists, return */
	if (group == nullptr) return;

	CompanyID c = CompanyID::Begin();
	for (const IniItem &item : group->Items()) {
		AIConfig *config = AIConfig::GetConfig(c, AIConfig::SSS_FORCE_NEWGAME);

		config->Change(item.Name());
		if (!config->HasScript()) {
			if (item.Name() != "none") {
				Debug(script, 0, "The AI by the name '{}' was no longer found, and removed from the list.", item.Name());
				continue;
			}
		}
		if (item.Value().has_value()) config->StringToSettings(*item.Value());
		++c;
		if (c >= MAX_COMPANIES) break;
	}
}

static void GameLoadConfig(const IniFile &ini, std::string_view grpname)
{
	const IniGroup *group = ini.GetGroup(grpname);

	/* Clean any configured GameScript */
	GameConfig::GetConfig(GameConfig::SSS_FORCE_NEWGAME)->Change(std::nullopt);

	/* If no group exists, return */
	if (group == nullptr || group->Items().empty()) return;

	const IniItem &item = group->Items().front();

	GameConfig *config = GameConfig::GetConfig(AIConfig::SSS_FORCE_NEWGAME);

	config->Change(item.Name());
	if (!config->HasScript()) {
		if (item.Name() != "none") {
			Debug(script, 0, "The GameScript by the name '{}' was no longer found, and removed from the list.", item.Name());
			return;
		}
	}
	if (item.Value().has_value()) config->StringToSettings(*item.Value());
}

/**
 * Load BaseGraphics set selection and configuration.
 */
static void GraphicsSetLoadConfig(IniFile &ini)
{
	if (const IniGroup *group = ini.GetGroup("misc"); group != nullptr) {
		/* Load old setting first. */
		if (const IniItem *item = group->GetItem("graphicsset"); item != nullptr && item->Value()) BaseGraphics::ini_data.name = *item->Value();
	}

	if (const IniGroup *group = ini.GetGroup("graphicsset"); group != nullptr) {
		/* Load new settings. */
		if (const IniItem *item = group->GetItem("name"); item != nullptr && item->Value()) BaseGraphics::ini_data.name = *item->Value();

		if (const IniItem *item = group->GetItem("shortname"); item != nullptr && item->Value() && item->Value()->size() == 8) {
			auto val = ParseInteger<uint32_t>(*item->Value(), 16);
			if (val.has_value()) {
				BaseGraphics::ini_data.shortname = std::byteswap<uint32_t>(*val);
			} else {
				ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
					GetEncodedString(STR_CONFIG_ERROR_INVALID_VALUE, *item->Value(), BaseGraphics::ini_data.name),
					WL_CRITICAL);
			}
		}

		if (const IniItem *item = group->GetItem("extra_version"); item != nullptr && item->Value()) {
			auto val = ParseInteger<uint32_t>(*item->Value());
			if (val.has_value()) {
				BaseGraphics::ini_data.extra_version = *val;
			} else {
				ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
					GetEncodedString(STR_CONFIG_ERROR_INVALID_VALUE, *item->Value(), BaseGraphics::ini_data.name),
					WL_CRITICAL);
			}
		}

		if (const IniItem *item = group->GetItem("extra_params"); item != nullptr && item->Value()) {
			auto params = ParseIntList(*item->Value());
			if (params.has_value()) {
				BaseGraphics::ini_data.extra_params = params.value();
			} else {
				ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
					GetEncodedString(STR_CONFIG_ERROR_ARRAY, BaseGraphics::ini_data.name),
					WL_CRITICAL);
			}
		}
	}
}

/**
 * Load a GRF configuration
 * @param ini       The configuration to read from.
 * @param grpname   Group name containing the configuration of the GRF.
 * @param is_static GRF is static.
 */
static OwnedGRFConfigList GRFLoadConfig(const IniFile &ini, std::string_view grpname, bool is_static)
{
	const IniGroup *group = ini.GetGroup(grpname);
	OwnedGRFConfigList list;

	if (group == nullptr) return list;

	uint num_grfs = 0;
	for (const IniItem &item : group->Items()) {
		GRFConfigPtr c{};

		std::array<uint8_t, 4> grfid_buf;
		MD5Hash md5sum;
		std::string_view item_name = item.Name();
		bool has_md5sum = false;

		/* Try reading "<grfid>|" and on success, "<md5sum>|". */
		auto grfid_pos = item_name.find("|");
		if (grfid_pos != std::string_view::npos) {
			std::string_view grfid_str = item_name.substr(0, grfid_pos);

			if (ConvertHexToBytes(grfid_str, grfid_buf)) {
				item_name = item_name.substr(grfid_pos + 1);

				auto md5sum_pos = item_name.find("|");
				if (md5sum_pos != std::string_view::npos) {
					std::string_view md5sum_str = item_name.substr(0, md5sum_pos);

					has_md5sum = ConvertHexToBytes(md5sum_str, md5sum);
					if (has_md5sum) item_name = item_name.substr(md5sum_pos + 1);
				}

				uint32_t grfid = grfid_buf[0] | (grfid_buf[1] << 8) | (grfid_buf[2] << 16) | (grfid_buf[3] << 24);
				if (has_md5sum) {
					const GRFConfig *s = FindGRFConfig(grfid, FGCM_EXACT, &md5sum);
					if (s != nullptr) c = MakeGRFConfig(*s);
				}
				if (c == nullptr && !FioCheckFileExists(std::string(item_name), NEWGRF_DIR)) {
					const GRFConfig *s = FindGRFConfig(grfid, FGCM_NEWEST_VALID);
					if (s != nullptr) c = MakeGRFConfig(*s);
				}
			}
		}
		std::string filename = std::string(item_name);

		if (c == nullptr) c = MakeGRFConfig(filename);

		/* Parse parameters */
		if (item.Value().has_value() && !item.Value()->empty()) {
			auto params = ParseIntList(*item.Value());
			if (params.has_value()) {
				SetParams(*c, params.value());
			} else {
				ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
					GetEncodedString(STR_CONFIG_ERROR_ARRAY, filename),
					WL_CRITICAL);
			}
		}

		/* Check if item is valid */
		if (!FillGRFDetails(*c, is_static) || c->flags.Test(GRFConfigFlag::Invalid)) {
			StringID reason;
			if (c->status == GCS_NOT_FOUND) {
				reason = STR_CONFIG_ERROR_INVALID_GRF_NOT_FOUND;
			} else if (c->flags.Test(GRFConfigFlag::Unsafe)) {
				reason = STR_CONFIG_ERROR_INVALID_GRF_UNSAFE;
			} else if (c->flags.Test(GRFConfigFlag::System)) {
				reason = STR_CONFIG_ERROR_INVALID_GRF_SYSTEM;
			} else if (c->flags.Test(GRFConfigFlag::Invalid)) {
				reason = STR_CONFIG_ERROR_INVALID_GRF_INCOMPATIBLE;
			} else {
				reason = STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN;
			}

			ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
				GetEncodedString(STR_CONFIG_ERROR_INVALID_GRF, filename.empty() ? item.Name() : filename, reason),
				WL_CRITICAL);
			continue;
		}

		/* Check for duplicate GRFID (will also check for duplicate filenames) */
		auto found = std::ranges::find_if(list, [&c](const auto &gc) { return gc->ident.grfid == c->ident.grfid; });
		if (found != std::end(list)) {
			ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
				GetEncodedString(STR_CONFIG_ERROR_DUPLICATE_GRFID, RustBytesView(c->filename), RustBytesView((*found)->filename)),
				WL_CRITICAL);
			continue;
		}

		if (is_static) {
			/* Mark file as static to avoid saving in savegame. */
			c->flags.Set(GRFConfigFlag::Static);
		} else if (++num_grfs > NETWORK_MAX_GRF_COUNT) {
			/* Check we will not load more non-static NewGRFs than allowed. This could trigger issues for game servers. */
			ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR),
				GetEncodedString(STR_NEWGRF_ERROR_TOO_MANY_NEWGRFS_LOADED), WL_CRITICAL);
			break;
		}

		/* Add item to list */
		InsertGRFConfig(list, list.size(), std::move(c));
	}

	return list;
}

static IniFileVersion LoadVersionFromConfig(const IniFile &ini)
{
	const IniGroup *group = ini.GetGroup("version");
	if (group == nullptr) return IFV_0;

	auto version_number = group->GetItem("ini_version");
	/* Older ini-file versions don't have this key yet. */
	if (version_number == nullptr || !version_number->Value().has_value()) return IFV_0;

	uint32_t version = 0;
	std::from_chars(version_number->Value()->data(), version_number->Value()->data() + version_number->Value()->size(), version);

	return static_cast<IniFileVersion>(version);
}

static void AISaveConfig(IniFile &ini, std::string_view grpname)
{
	IniGroup &group = ini.GetOrCreateGroup(grpname);
	group.Clear();

	for (CompanyID c = CompanyID::Begin(); c < MAX_COMPANIES; ++c) {
		AIConfig *config = AIConfig::GetConfig(c, AIConfig::SSS_FORCE_NEWGAME);
		std::string name;
		std::string value = config->SettingsToString();

		if (config->HasScript()) {
			name = config->GetName();
		} else {
			name = "none";
		}

		group.CreateItem(name).SetValue(value);
	}
}

static void GameSaveConfig(IniFile &ini, std::string_view grpname)
{
	IniGroup &group = ini.GetOrCreateGroup(grpname);
	group.Clear();

	GameConfig *config = GameConfig::GetConfig(AIConfig::SSS_FORCE_NEWGAME);
	std::string name;
	std::string value = config->SettingsToString();

	if (config->HasScript()) {
		name = config->GetName();
	} else {
		name = "none";
	}

	group.CreateItem(name).SetValue(value);
}

/**
 * Save the version of OpenTTD to the ini file.
 * @param ini the ini to write to
 */
static void SaveVersionInConfig(IniFile &ini)
{
	IniGroup &group = ini.GetOrCreateGroup("version");
	group.GetOrCreateItem("version_string").SetValue(_openttd_revision);
	group.GetOrCreateItem("version_number").SetValue(fmt::format("{:08X}", _openttd_newgrf_version));
	group.GetOrCreateItem("ini_version").SetValue(fmt::format("{}", INIFILE_VERSION));
}

/**
 * Save BaseGraphics set selection and configuration.
 */
static void GraphicsSetSaveConfig(IniFile &ini)
{
	const GraphicsSet *used_set = BaseGraphics::GetUsedSet();
	if (used_set == nullptr) return;

	IniGroup &group = ini.GetOrCreateGroup("graphicsset");
	group.Clear();

	group.GetOrCreateItem("name").SetValue(used_set->Name());
	group.GetOrCreateItem("shortname").SetValue(fmt::format("{:08X}", std::byteswap(used_set->base.shortname)));

	const GRFConfig *extra_cfg = used_set->GetExtraConfig();
	if (extra_cfg != nullptr && !extra_cfg->param.empty()) {
		group.GetOrCreateItem("extra_version").SetValue(fmt::format("{}", extra_cfg->version));
		group.GetOrCreateItem("extra_params").SetValue(GRFBuildParamList(*extra_cfg));
	}
}

/* Save a GRF configuration to the given group name */
static void GRFSaveConfig(IniFile &ini, std::string_view grpname, const GRFConfigList &list)
{
	IniGroup &group = ini.GetOrCreateGroup(grpname);
	group.Clear();

	for (const auto &c : list) {
		std::string key = fmt::format("{:08X}|{}|{}", std::byteswap(c->ident.grfid),
				FormatArrayAsHex(c->ident.md5sum), RustBytesView(c->filename));
		group.GetOrCreateItem(key).SetValue(GRFBuildParamList(*c));
	}
}

/** Handler for saving/loading the lists of the network, which are all private, to the configuration file. */
static void HandleNetworkLists(IniFile &private_ini, auto proc_list)
{
	proc_list(private_ini, "server_bind_addresses", _network_bind_list);
	proc_list(private_ini, "servers", _network_host_list);
	proc_list(private_ini, "bans", _network_ban_list);
	proc_list(private_ini, "server_authorized_keys", _settings_client.network.server_authorized_keys);
	proc_list(private_ini, "rcon_authorized_keys", _settings_client.network.rcon_authorized_keys);
	proc_list(private_ini, "admin_authorized_keys", _settings_client.network.admin_authorized_keys);
}

/**
 * Check whether a conversion should be done, and based on what old setting information.
 *
 * To prevent errors when switching back and forth between older and newer
 * version of OpenTTD, the type of a setting is never changed. Instead, the
 * setting is renamed, and this function is used to check whether a conversion
 * between the old and new setting is required.
 *
 * This checks if the new setting doesn't exist, and if the old does.
 *
 * Doing it this way means that if you switch to an older client, the old
 * setting is used, and only on the first time starting a new client, the
 * old setting is converted to the new. After that, they are independent
 * of each other. And you can safely, without errors on either, switch
 * between old and new client.
 *
 * @param ini The ini-file to use.
 * @param group The group the setting is in.
 * @param old_var The old name of the setting.
 * @param new_var The new name of the setting.
 * @param[out] old_item The old item to base upgrading on.
 * @return Whether upgrading should happen; if false, old_item is a nullptr.
 */
bool IsConversionNeeded(const ConfigIniFile &ini, const std::string &group, const std::string &old_var, const std::string &new_var, const IniItem **old_item)
{
	*old_item = nullptr;

	const IniGroup *igroup = ini.GetGroup(group);
	/* If the group doesn't exist, there is nothing to convert. */
	if (igroup == nullptr) return false;

	const IniItem *tmp_old_item = igroup->GetItem(old_var);
	const IniItem *new_item = igroup->GetItem(new_var);

	/* If the old item doesn't exist, there is nothing to convert. */
	if (tmp_old_item == nullptr) return false;

	/* If the new item exists, it means conversion was already done. We only
	 * do the conversion the first time, and after that these settings are
	 * independent. This allows users to freely change between older and
	 * newer clients without breaking anything. */
	if (new_item != nullptr) return false;

	*old_item = tmp_old_item;
	return true;
}

/**
 * Load the values from the configuration files
 * @param startup Load the minimal amount of the configuration to "bootstrap" the blitter and such.
 */
void LoadFromConfig(bool startup)
{
	ConfigIniFile generic_ini(_config_file);
	ConfigIniFile private_ini(_private_file);
	ConfigIniFile secrets_ini(_secrets_file);
	ConfigIniFile favs_ini(_favs_file);

	if (!startup) ResetCurrencies(false); // Initialize the array of currencies, without preserving the custom one

	IniFileVersion generic_version = LoadVersionFromConfig(generic_ini);

	if (startup) {
		GraphicsSetLoadConfig(generic_ini);
	}

	/* Before the split of private/secrets, we have to look in the generic for these settings. */
	bool split = generic_version >= IFV_PRIVATE_SECRETS;
	ConfigIniFile &private_settings = split ? private_ini : generic_ini;
	openttd_rust_load_setting_tables(generic_ini, private_settings, split ? secrets_ini : generic_ini, startup);
	if (!startup) HandleNetworkLists(private_settings, [](IniFile &ini, std::string_view grpname, auto &list) { IniLoadSettingList(ini, grpname, list); });

	/* Load basic settings only during bootstrap, load other settings not during bootstrap */
	if (!startup) {
		if (generic_version < IFV_LINKGRAPH_SECONDS) {
			_settings_newgame.linkgraph.recalc_interval *= CalendarTime::SECONDS_PER_DAY;
			_settings_newgame.linkgraph.recalc_time     *= CalendarTime::SECONDS_PER_DAY;
		}

		/* Move use_relay_service from generic_ini to private_ini. */
		if (generic_version < IFV_NETWORK_PRIVATE_SETTINGS) {
			const IniGroup *network = generic_ini.GetGroup("network");
			if (network != nullptr) {
				const IniItem *use_relay_service = network->GetItem("use_relay_service");
				if (use_relay_service != nullptr) {
					if (use_relay_service->Value() == "never") {
						_settings_client.network.use_relay_service = UseRelayService::URS_NEVER;
					} else if (use_relay_service->Value() == "ask") {
						_settings_client.network.use_relay_service = UseRelayService::URS_ASK;
					} else if (use_relay_service->Value() == "allow") {
						_settings_client.network.use_relay_service = UseRelayService::URS_ALLOW;
					}
				}
			}
		}

		const IniItem *old_item;

		if (generic_version < IFV_GAME_TYPE && IsConversionNeeded(generic_ini, "network", "server_advertise", "server_game_type", &old_item)) {
			_settings_client.network.server_game_type = openttd_rust_parse_bool_setting(RustByteSpan(*old_item->Value())) != 0 ? SERVER_GAME_TYPE_PUBLIC : SERVER_GAME_TYPE_LOCAL;
		}

		if (generic_version < IFV_AUTOSAVE_RENAME && IsConversionNeeded(generic_ini, "gui", "autosave", "autosave_interval", &old_item)) {
			static const OpenTTDByteSpan _old_autosave_interval[] = {RustByteSpan("off"), RustByteSpan("monthly"), RustByteSpan("quarterly"), RustByteSpan("half year"), RustByteSpan("yearly")};
			auto old_value = openttd_rust_parse_one_of_many_setting(RustByteSpan(*old_item->Value()), _old_autosave_interval, std::size(_old_autosave_interval));

			switch (old_value) {
				case 0: _settings_client.gui.autosave_interval = 0; break;
				case 1: _settings_client.gui.autosave_interval = 10; break;
				case 2: _settings_client.gui.autosave_interval = 30; break;
				case 3: _settings_client.gui.autosave_interval = 60; break;
				case 4: _settings_client.gui.autosave_interval = 120; break;
				default: break;
			}
		}

		/* Persist the right click close option from older versions. */
		if (generic_version < IFV_RIGHT_CLICK_CLOSE && IsConversionNeeded(generic_ini, "gui", "right_mouse_wnd_close", "right_click_wnd_close", &old_item)) {
			_settings_client.gui.right_click_wnd_close = openttd_rust_parse_bool_setting(RustByteSpan(*old_item->Value())) != 0 ? RCC_YES : RCC_NO;
		}

		OwnedGRFConfigList newgame = GRFLoadConfig(generic_ini, "newgrf", false);
		MoveGRFConfigList(_grfconfig_newgame, newgame);
		OwnedGRFConfigList statics = GRFLoadConfig(generic_ini, "newgrf-static", true);
		MoveGRFConfigList(_grfconfig_static, statics);
		AILoadConfig(generic_ini, "ai_players");
		GameLoadConfig(generic_ini, "game_scripts");
		PickerLoadConfig(favs_ini);
		BadgeClassLoadConfig(favs_ini);

		openttd_rust_load_old_gameopt_settings(generic_ini);

		ValidateSettings();
		DebugReconsiderSendRemoteMessages();

		/* Display scheduled errors */
		openttd_rust_take_setting_errors([](OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg) noexcept {
			ScheduleErrorMessage(ErrorMessageData{EncodedString{std::string{RustByteSpanView(summary_msg)}}, EncodedString{std::string{RustByteSpanView(detailed_msg)}}});
		});
		if (FindWindowById(WC_ERRMSG, 0) == nullptr) ShowFirstError();
	}
}

/** Save the values to the configuration file */
void SaveToConfig()
{
	ConfigIniFile generic_ini(_config_file);
	ConfigIniFile private_ini(_private_file);
	ConfigIniFile secrets_ini(_secrets_file);
	ConfigIniFile favs_ini(_favs_file);

	IniFileVersion generic_version = LoadVersionFromConfig(generic_ini);

	/* If we newly create the private/secrets file, add a dummy group on top
	 * just so we can add a comment before it (that is how IniFile works).
	 * This to explain what the file is about. After doing it once, never touch
	 * it again, as otherwise we might be reverting user changes. */
	if (IniGroup *group = private_ini.GetGroup("private"); group != nullptr) group->SetComment("; This file possibly contains private information which can identify you as person.\n");
	if (IniGroup *group = secrets_ini.GetGroup("secrets"); group != nullptr) group->SetComment("; Do not share this file with others, not even if they claim to be technical support.\n; This file contains saved passwords and other secrets that should remain private to you!\n");

	if (generic_version == IFV_0) {
		/* Remove some obsolete groups. These have all been loaded into other groups. */
		generic_ini.RemoveGroup("patches");
		generic_ini.RemoveGroup("yapf");
		generic_ini.RemoveGroup("gameopt");

		/* Remove all settings from the generic ini that are now in the private ini. */
		generic_ini.RemoveGroup("server_bind_addresses");
		generic_ini.RemoveGroup("servers");
		generic_ini.RemoveGroup("bans");
		/* Nor those that are now in the secrets ini. */
		openttd_rust_remove_private_setting_entries(generic_ini);
	}

	if (generic_version < IFV_REMOVE_GENERATION_SEED) {
		IniGroup *game_creation = generic_ini.GetGroup("game_creation");
		if (game_creation != nullptr) {
			game_creation->RemoveItem("generation_seed");
		}
	}

	/* These variables are migrated from generic ini to private ini now. */
	if (generic_version < IFV_NETWORK_PRIVATE_SETTINGS) {
		IniGroup *network = generic_ini.GetGroup("network");
		if (network != nullptr) {
			network->RemoveItem("use_relay_service");
		}
	}

	openttd_rust_save_setting_tables(generic_ini, private_ini, secrets_ini);
	HandleNetworkLists(private_ini, [](IniFile &ini, std::string_view grpname, auto &list) { IniSaveSettingList(ini, grpname, list); });
	GraphicsSetSaveConfig(generic_ini);
	GRFSaveConfig(generic_ini, "newgrf", _grfconfig_newgame);
	GRFSaveConfig(generic_ini, "newgrf-static", _grfconfig_static);
	AISaveConfig(generic_ini, "ai_players");
	GameSaveConfig(generic_ini, "game_scripts");
	PickerSaveConfig(favs_ini);
	BadgeClassSaveConfig(favs_ini);

	SaveVersionInConfig(generic_ini);
	SaveVersionInConfig(private_ini);
	SaveVersionInConfig(secrets_ini);
	SaveVersionInConfig(favs_ini);

	generic_ini.SaveToDisk(_config_file);
	private_ini.SaveToDisk(_private_file);
	secrets_ini.SaveToDisk(_secrets_file);
	favs_ini.SaveToDisk(_favs_file);
}

/**
 * Get the list of known NewGrf presets.
 * @returns List of preset names.
 */
StringList GetGRFPresetList()
{
	StringList list;

	ConfigIniFile ini(_config_file);
	for (const IniGroup &group : ini.Groups()) {
		if (group.Name().starts_with("preset-")) {
			list.emplace_back(group.Name().substr(7));
		}
	}

	return list;
}

/**
 * Load a NewGRF configuration by preset-name.
 * @param config_name Name of the preset.
 * @return NewGRF configuration.
 * @see GetGRFPresetList
 */
OwnedGRFConfigList LoadGRFPresetFromConfig(std::string_view config_name)
{
	std::string section("preset-");
	section += config_name;

	ConfigIniFile ini(_config_file);
	OwnedGRFConfigList config = GRFLoadConfig(ini, section, false);

	return config;
}

/**
 * Save a NewGRF configuration with a preset name.
 * @param config_name Name of the preset.
 * @param config      NewGRF configuration to save.
 * @see GetGRFPresetList
 */
void SaveGRFPresetToConfig(std::string_view config_name, GRFConfigList &config)
{
	std::string section("preset-");
	section += config_name;

	ConfigIniFile ini(_config_file);
	GRFSaveConfig(ini, section, config);
	ini.SaveToDisk(_config_file);
}

/**
 * Delete a NewGRF configuration by preset name.
 * @param config_name Name of the preset.
 */
void DeleteGRFPresetFromConfig(std::string_view config_name)
{
	std::string section("preset-");
	section += config_name;

	ConfigIniFile ini(_config_file);
	ini.RemoveGroup(section);
	ini.SaveToDisk(_config_file);
}

/** Call a validation of a name, which may change the name also when it refuses. */
static uint8_t ValidateSettingName(bool (*validate)(std::string &), RustVector<uint8_t> *name) noexcept
{
	std::string text{RustBytesView(*name)};
	bool valid = validate(text);
	RustBytesAssign(*name, text);
	return valid;
}

const OpenTTDSettingServices &GetRustSettingServices() noexcept
{
	static const OpenTTDSettingServices services{
		.adjust_gui_zoom = [](uint8_t automatic) noexcept -> uint8_t { return AdjustGUIZoom(automatic != 0); },
		.build_land_legend = []() noexcept { BuildLandLegend(); },
		.clock = &GetRustClockServices(),
		.company = &GetRustCompanyServices(),
		.constrain_all_viewports_zoom = []() noexcept { ConstrainAllViewportsZoom(); },
		.engines = &GetRustEngineLoadingServices(),
		.network = &GetRustNetworkLifecycleServices(),
		.network_server_send_config_update = []() noexcept { NetworkServerSendConfigUpdate(); },
		.network_update_client_name = [](OpenTTDByteSpan client_name) noexcept { NetworkUpdateClientName(std::string{RustByteSpanView(client_name)}); },
		.network_update_server_game_type = []() noexcept { NetworkUpdateServerGameType(); },
		.network_validate_client_name = [](RustVector<uint8_t> *client_name) noexcept { return ValidateSettingName(NetworkValidateClientName, client_name); },
		.network_validate_server_name = [](RustVector<uint8_t> *server_name) noexcept { return ValidateSettingName(NetworkValidateServerName, server_name); },
		.position_main_toolbar = []() noexcept { PositionMainToolbar(nullptr); },
		.position_network_chat_window = []() noexcept { PositionNetworkChatWindow(nullptr); },
		.position_news_message = []() noexcept { PositionNewsMessage(nullptr); },
		.position_statusbar = []() noexcept { PositionStatusbar(nullptr); },
		.reset_signal_variant = []() noexcept { ResetSignalVariant(); },
		.save_to_config = []() noexcept { SaveToConfig(); },
		.schedule = &LinkGraphSchedule::services,
		.session = []() noexcept { return &GetRustSessionServices(); },
		.setup_widget_dimensions = []() noexcept { SetupWidgetDimensions(); },
		.shared = &GetRustSharedServices(),
		.transactions = &GetRustVehicleTransactionServices(),
		.update_all_town_virt_coords = []() noexcept { UpdateAllTownVirtCoords(); },
	};
	return services;
}
/* Bound before main: the crash handler describes settings too. */
[[maybe_unused]] static const bool _rust_settings_bound = (openttd_rust_settings_bind(&GetRustSettingServices()), true);
bool CheckAbi_settings() { return AbiServicesComplete(GetRustSettingServices()); }
static_assert(DEF_SERVINT_DAYS_TRAINS == 150 && DEF_SERVINT_DAYS_ROADVEH == 150 && DEF_SERVINT_DAYS_AIRCRAFT == 100 && DEF_SERVINT_DAYS_SHIPS == 360 && MIN_SERVINT_DAYS == 30 && MAX_SERVINT_DAYS == 800);
static_assert(MIN_SERVINT_MINUTES == 1 && MAX_SERVINT_MINUTES == 30);
static_assert(DEF_SERVINT_PERCENT == 50 && MIN_SERVINT_PERCENT == 5 && MAX_SERVINT_PERCENT == 90 && AM_ORIGINAL == 0 && CCF_TRACK.base() == 0);
static_assert(CalendarTime::DEF_MINUTES_PER_YEAR == 12 && CalendarTime::FROZEN_MINUTES_PER_YEAR == 0 && CalendarTime::MAX_MINUTES_PER_YEAR == 10080);

CommandCost CmdChangeSetting(DoCommandFlags flags, const std::string &name, int32_t value)
{
	CommandCost cost;
	openttd_rust_cmd_change_setting(RustCommandCost(&cost), flags.base(), RustByteSpan(name), value);
	return cost;
}

CommandCost CmdChangeCompanySetting(DoCommandFlags flags, const std::string &name, int32_t value)
{
	CommandCost cost;
	openttd_rust_cmd_change_company_setting(RustCommandCost(&cost), flags.base(), RustByteSpan(name), value);
	return cost;
}

/** Set a setting with the text of its value. */
void IConsoleSetSetting(std::string_view name, std::string_view value, bool force_newgame) { openttd_rust_iconsole_set_setting(RustByteSpan(name), RustByteSpan(value), force_newgame); }

void IConsoleSetSetting(std::string_view name, int value)
{
	const SettingDesc *sd = GetSettingFromName(name);
	assert(sd != nullptr);
	SetSettingValue(sd->AsIntSetting(), value);
}

/** Output value of a specific setting to the console. */
void IConsoleGetSetting(std::string_view name, bool force_newgame) { openttd_rust_iconsole_get_setting(RustByteSpan(name), force_newgame); }

/** List all settings, or those whose name contains the prefilter, and their value to the console. */
void IConsoleListSettings(std::string_view prefilter) { openttd_rust_iconsole_list_settings(RustByteSpan(prefilter)); }

std::vector<const SettingDesc *> GetSandboxSettings()
{
	std::vector<const SettingDesc *> collection;
	openttd_rust_sandbox_settings(&collection, [](void *target, const OpenTTDSettingDesc *sd) noexcept {
		static_cast<std::vector<const SettingDesc *> *>(target)->push_back(static_cast<const SettingDesc *>(sd));
	});
	return collection;
}
