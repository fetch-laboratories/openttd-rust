/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class WideInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "中文AI"; }
	function GetShortName() { return "WIDE"; }
	function GetDescription() { return "Discovery fixture 中文AI v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
}
RegisterAI(WideInfo());
