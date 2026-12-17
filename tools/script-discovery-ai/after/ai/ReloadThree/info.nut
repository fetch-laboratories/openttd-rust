/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class ReloadThreeInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Reload"; }
	function GetShortName() { return "RELD"; }
	function GetDescription() { return "Discovery fixture Reload v3."; }
	function GetVersion() { return 3; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function MinVersionToLoad() { return 2; }
}
RegisterAI(ReloadThreeInfo());
