/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class DevGSInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "DevGS"; }
	function GetShortName() { return "DVGS"; }
	function GetDescription() { return "A developer-only Game Script."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function IsDeveloperOnly() { return true; }
}
RegisterGS(DevGSInfo());
