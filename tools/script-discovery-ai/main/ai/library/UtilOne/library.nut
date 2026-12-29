/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class DiscoveryUtilLib extends AILibrary {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "DiscoveryUtil"; }
	function GetShortName() { return "DUTL"; }
	function GetDescription() { return "Discovery library v1."; }
	function GetVersion() { return 1; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "DiscoveryUtil"; }
	function GetCategory() { return "util"; }
}
RegisterLibrary(DiscoveryUtilLib());
