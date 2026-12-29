/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class MigrationStringsGSInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "MigrationStringsGS"; }
	function GetShortName() { return "HSTR"; }
	function GetDescription() { return "GameScript strings: translations and their compiler's messages."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-25"; }
	function CreateInstance() { return "MigrationStringsGS"; }
}
RegisterGS(MigrationStringsGSInfo());
