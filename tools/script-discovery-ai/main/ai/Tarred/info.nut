/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class TarredInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Tarred"; }
	function GetShortName() { return "TARR"; }
	function GetDescription() { return "Discovery fixture Tarred v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
}
RegisterAI(TarredInfo());
