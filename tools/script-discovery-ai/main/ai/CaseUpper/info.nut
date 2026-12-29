/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class CaseUpperInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "ALPHA"; }
	function GetShortName() { return "ALPU"; }
	function GetDescription() { return "Discovery fixture ALPHA v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(CaseUpperInfo());
