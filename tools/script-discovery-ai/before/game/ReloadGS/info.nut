/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class ReloadGSInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "ReloadGS"; }
	function GetShortName() { return "RLGS"; }
	function GetDescription() { return "Discovery fixture ReloadGS v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function GetURL() { return "https://example.invalid/reloadgs-before"; }
	function CreateInstance() { return "Discovery"; }
	function GetSettings() {
		AddSetting({name = "level", description = "A level", min_value = 0, max_value = 10, default_value = 1, flags = CONFIG_NONE});
		/* In-game, so it is not anchored or saved: its value comes from the linked info. */
		AddSetting({name = "bonus", description = "A bonus", min_value = 0, max_value = 10, default_value = 4, flags = CONFIG_INGAME});
	}
}
RegisterGS(ReloadGSInfo());
