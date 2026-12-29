/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class BadApiInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "BadApi"; }
	function GetShortName() { return "BAPI"; }
	function GetDescription() { return "Discovery fixture BadApi v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "0.1"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(BadApiInfo());
