/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class CaseLowerInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "alpha"; }
	function GetShortName() { return "ALPH"; }
	function GetDescription() { return "Discovery fixture alpha v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(CaseLowerInfo());
