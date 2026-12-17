/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class LabelUndefInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "LabelUndef"; }
	function GetShortName() { return "LUND"; }
	function GetDescription() { return "Discovery fixture LabelUndef v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddLabels("nothing", {_0 = "zero"});
	}
}
RegisterAI(LabelUndefInfo());
