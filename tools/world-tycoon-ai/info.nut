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
	/* What a world asks for beyond the works that every world of this script plays. */
	function GetSettings() {
		AddSetting({ name = "landscape", description = "Waterways, tunnels and pre-signals", default_value = 0, flags = CONFIG_BOOLEAN });
		AddSetting({ name = "freight", description = "Number of the cargo to carry from a primary to a secondary industry", min_value = -1, max_value = 63, default_value = -1, flags = CONFIG_NONE });
	}
}
RegisterAI(WorldTycoonInfo());
