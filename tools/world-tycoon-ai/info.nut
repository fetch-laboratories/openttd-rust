/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class WorldTycoonInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "WorldTycoon"; }
	function GetDescription() { return "Builds and runs one of everything the climate offers."; }
	function GetVersion() { return 1; }
	function GetDate() { return "2026-12-28"; }
	function CreateInstance() { return "WorldTycoon"; }
	function GetShortName() { return "WTYC"; }
	function GetAPIVersion() { return "15"; }
}
RegisterAI(WorldTycoonInfo());
