/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class ShortInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Short"; }
	function GetShortName() { return "SHO"; }
	function GetDescription() { return "Discovery fixture Short v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(ShortInfo());
