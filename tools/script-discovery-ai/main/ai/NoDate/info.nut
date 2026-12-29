/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class NoDateInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "NoDate"; }
	function GetShortName() { return "NODA"; }
	function GetDescription() { return "Discovery fixture NoDate v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function CreateInstance() { return "Discovery"; }
}
RegisterAI(NoDateInfo());
