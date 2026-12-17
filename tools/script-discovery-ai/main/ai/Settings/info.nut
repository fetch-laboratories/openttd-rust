/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class SettingsInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Settings"; }
	function GetShortName() { return "SETT"; }
	function GetDescription() { return "Discovery fixture Settings v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "flag", description = "A boolean", default_value = 1, flags = CONFIG_BOOLEAN});
		AddSetting({name = "ranged", description = "A range", min_value = -5, max_value = 5, default_value = -2, step_size = 2, flags = CONFIG_INGAME});
		AddSetting({name = "medium", description = "Medium only", min_value = 0, max_value = 100, easy_value = 1, medium_value = 42, hard_value = 3, flags = CONFIG_NONE});
		AddSetting({name = "a=b,c", description = "Sanitized", min_value = 0, max_value = 9, default_value = 7, flags = CONFIG_NONE});
		AddLabels("ranged", {_0 = "zero", __1 = "minus one"});
	}
}
RegisterAI(SettingsInfo());
