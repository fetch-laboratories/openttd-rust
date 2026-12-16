/* OpenTTD-Rust admin protocol evidence, licensed under GPLv2. */
class AdminProtocolEchoInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "AdminProtocolEcho"; }
	function GetShortName() { return "APEc"; }
	function GetDescription() { return "Answers each admin-port event with the table it carried."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-16"; }
	function CreateInstance() { return "AdminProtocolEcho"; }
}
RegisterGS(AdminProtocolEchoInfo());
