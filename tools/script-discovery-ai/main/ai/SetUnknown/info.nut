/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class SetUnknownInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "SetUnknown"; }
	function GetShortName() { return "SUNK"; }
	function GetDescription() { return "Discovery fixture SetUnknown v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "s", description = "Unknown", min_value = 0, max_value = 1, default_value = 0, flags = CONFIG_NONE, colour = 3});
	}
}
RegisterAI(SetUnknownInfo());
