/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class TwinOneInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Twin"; }
	function GetShortName() { return "TWIN"; }
	function GetDescription() { return "Discovery fixture Twin v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(TwinOneInfo());
