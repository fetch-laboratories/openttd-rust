/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class NotRandomInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "NotRandom"; }
	function GetShortName() { return "NRND"; }
	function GetDescription() { return "Discovery fixture NotRandom v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
}
RegisterAI(NotRandomInfo());
