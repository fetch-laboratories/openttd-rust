/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class WorldDirectorInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "WorldDirector"; }
	function GetDescription() { return "Uses what only a game script may do on the companies of a world."; }
	function GetVersion() { return 1; }
	function GetDate() { return "2026-12-28"; }
	function CreateInstance() { return "WorldDirector"; }
	function GetShortName() { return "WDIR"; }
	function GetAPIVersion() { return "15"; }
}
RegisterGS(WorldDirectorInfo());
