/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/* Labels whose walk labels the same setting at its first step. */
class ReentrantLabels {
	info = null;
	constructor(info) { this.info = info; }
	function _nexti(previous) {
		if (previous == null) { this.info.AddLabels("s", {_5 = "five"}); return "_0"; }
		return null;
	}
	function _get(index) { return "zero"; }
}
class LabelReenterInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "LabelReenter"; }
	function GetShortName() { return "LREN"; }
	function GetDescription() { return "Discovery fixture LabelReenter v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "s", description = "Reentered labels", min_value = 0, max_value = 10, default_value = 0, flags = CONFIG_NONE});
		AddLabels("s", ReentrantLabels(this));
	}
}
RegisterAI(LabelReenterInfo());
