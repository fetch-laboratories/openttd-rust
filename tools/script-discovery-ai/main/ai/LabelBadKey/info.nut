/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class LabelBadKeyInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "LabelBadKey"; }
	function GetShortName() { return "LBAD"; }
	function GetDescription() { return "Discovery fixture LabelBadKey v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "s", description = "Bad key", min_value = 0, max_value = 10, default_value = 0, flags = CONFIG_NONE});
		AddLabels("s", {_x = "not a number"});
	}
}
RegisterAI(LabelBadKeyInfo());
