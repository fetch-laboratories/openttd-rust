/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class SetNoMaxInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "SetNoMax"; }
	function GetShortName() { return "SNOM"; }
	function GetDescription() { return "Discovery fixture SetNoMax v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "s", description = "No max", min_value = 0, default_value = 0, flags = CONFIG_NONE});
	}
}
RegisterAI(SetNoMaxInfo());
